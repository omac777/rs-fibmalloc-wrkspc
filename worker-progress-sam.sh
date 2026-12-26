#!/usr/bin/env bash
# worker-progress-sam.sh — live progress for a swarm worker, without waiting for it to report.
#
# Use this ALONGSIDE `swarm list`, which is first-class and usually enough on its own: it prints per-worker
# Activity (thinking / working / busy), Progress (n/m todos), Work (tokens/10s, turn count), and Files touched,
# live. What `swarm list` cannot show is WHAT the worker is doing right now, and it will not tell you why a lane
# is silent. The journal fills that gap.
#
# The trap that produced this script: `swarm status` does NOT accept a worker target. Its session_ids argument is
# ignored and it always returns the requester's own snapshot, and its `status_age` field is the requester's age,
# so it reads as "worker silent for 90 minutes" while the worker is actively working. `swarm summary` needs an
# exact session id (the short name `list` prints is rejected) and refuses a busy session outright. Verifying
# progress by whether the worker's artifact files exist yet is worse than useless, because reading and authoring
# both precede any file. Both lanes were alive here while I judged one stuck for 45 minutes.
#
# The session journal IS the tee-equivalent: jcode appends every assistant block (reasoning, tool_use) and
# tool_result to
#   ~/.jcode/sessions/session_<name>_<id>.journal.jsonl
# as it happens, within seconds. This script turns that into a readable timeline.
#
# Usage:
#   ./worker-progress-sam.sh                 # all worker journals, one status line each
#   ./worker-progress-sam.sh parrot          # tail parrot's last 15 actions
#   ./worker-progress-sam.sh parrot 40       # last 40
#   ./worker-progress-sam.sh --watch parrot  # follow, like tail -f
set -uo pipefail

SESS_DIR="${JCODE_HOME:-$HOME/.jcode}/sessions"

resolve_journal() { # name -> newest matching journal path
  local name="$1"
  ls -1t "$SESS_DIR"/session_"${name}"_*.journal.jsonl 2>/dev/null | head -1
}

status_line() { # path -> "<name> <age>s ago, <n> journal entries, last: <what>"
  local f="$1" age n last
  age=$(( $(date +%s) - $(stat -c %Y "$f") ))
  n=$(wc -l < "$f")
  last=$(tail -1 "$f" | jq -r '
      (.append_messages // [])[0] as $m
    | if $m == null then "?" else
      (($m.content // []) | if type == "array" then .[0] else {} end) as $b
      | "\($b.type // "msg"):\(($b.name // "") )\(($b.text // "") [0:70])"
      end' 2>/dev/null | tr -d '\n')
  printf '%-28s %5ss ago  %4s entries  last: %.90s\n' \
    "$(basename "$f" .journal.jsonl | sed 's/^session_//; s/_[0-9a-f]*_[0-9a-f]*$//')" "$age" "$n" "$last"
}

tail_actions() { # path k -> readable timeline
  local f="$1" k="${2:-15}"
  tail -"$((k * 2))" "$f" | jq -r '
    .append_messages // [] | .[] |
    (.content // []) as $c |
    if ($c | type) == "array" then $c[] else empty end |
    if .type == "tool_use" then "  tool  \(.name)  \((.input.command // .input.file_path // .input.query // .input.intent // "") | tostring | .[0:150])"
    elif .type == "reasoning" then "  think \((.text // .thinking // "") | gsub("\n"; " ") | .[0:150])"
    else empty end
  ' 2>/dev/null | tail -"$k"
}

if [ "$#" -eq 0 ]; then
  echo "== worker journals, newest first (age is liveness: <120s means working now) =="
  for f in $(ls -1t "$SESS_DIR"/*.journal.jsonl 2>/dev/null | head -12); do status_line "$f"; done
  exit 0
fi

if [ "${1:-}" = "--watch" ]; then
  shift
  j=$(resolve_journal "${1:-}")
  [ -n "$j" ] || { echo "no journal for '${1:-}'"; exit 1; }
  echo "watching $j"
  # The journal appends one JSON object per line, so tail -f piped to jq -R is a live timeline.
  tail -n 0 -F "$j" | while IFS= read -r line; do
    printf '%s' "$line" | jq -r '
      .append_messages // [] | .[] | (.content // []) |
      if type == "array" then .[] else empty end |
      if .type == "tool_use" then "  [\(.name)] \((.input.command // .input.file_path // .input.query // "") | tostring | .[0:130])"
      elif .type == "reasoning" then "  (think) \((.text // .thinking // "") | gsub("\n"; " ") | .[0:130])"
      else empty end' 2>/dev/null
  done
  exit 0
fi

j=$(resolve_journal "$1")
if [ -z "$j" ]; then echo "no journal for '$1'"; exit 1; fi
status_line "$j"
echo "── last ${2:-15} actions ──"
tail_actions "$j" "${2:-15}"
