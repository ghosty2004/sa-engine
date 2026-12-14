#!/usr/bin/env bash
# All-ports L3 check of the current build on every corpus recording, the recordings spread over several lanes
# in parallel (one port-l2.sh "plain rust" run per recording, each with its own tag).
#
#   tools/e2e/verify-all.sh TAG LANE[,LANE...] [quick | RECORDING...]
#
# Default recordings: the grove walk plus every target/e2e/corpus/*.sarec and target/e2e/corpus2/*.sarec (13 + 7
# CORPUS-2 programs: cheat-themes, cheat-vehicles, script-world, missions, missions-2, missions-3, side-jobs; master integration). `quick`: the
# 4 corpus recordings that together call the most ports (INF-10 coverage, greedy set cover, 2026-12-13): car-ai
# 7,415 of the 8,456 ports any recording calls, + driving 405, + air-water 191, + save-load 183 (saves, SAVE-1)
# = 96.9 %; for agent iteration, never instead of the full set before integration. Up to one worker per lane
# (4 lanes: 17 recordings in ~5 rounds). Prints one line per recording
# (PASS/FAIL with the comparison line) and exits non-zero if any recording is not IDENTICAL.
# Env: SA_ROOT (checkout holding wine/ and the corpus; default: the repo; the DLL is always built from this
# script's checkout into CARGO_TARGET_DIR or its target/), MEM (systemd scope MemoryMax per run, default 6G).
set -uo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
SRC="$(cd "$HERE/../.." && pwd)"   # the checkout under test (a worktree builds and tests its own code)
ROOT="${SA_ROOT:-$SRC}"            # the checkout holding wine/, the corpus and the shared outputs
TAG="${1:?usage: $0 TAG LANES [REC...]}"
IFS=, read -r -a LANES <<< "${2:?usage: $0 TAG LANES [REC...]}"
shift 2
RECS=("$@")
if [ "${RECS[*]}" = quick ]; then
    RECS=()
    for r in car-ai driving air-water save-load; do RECS+=("$ROOT/target/e2e/corpus/$r.sarec"); done
fi
if [ ${#RECS[@]} -eq 0 ]; then
    RECS=("$ROOT/target/e2e/lane-2/inf4/rec.sarec")
    for r in "$ROOT"/target/e2e/corpus/*.sarec "$ROOT"/target/e2e/corpus2/*.sarec; do
        [ -e "$r" ] && RECS+=("$r")
    done
fi
# Always test the current tree: build the DLL and launcher first (a stale DLL silently tests old code).
# Built in the shared build directory (tools/lib/build.sh) and copied into this checkout's target/, where
# port-l2.sh reads them; the host tools too (satool, sa-oracle: the spec and the trace comparison).
if [ -z "${VERIFY_NO_BUILD:-}" ]; then
    BUILD_ROOT="$SRC"
    # shellcheck source=../lib/build.sh
    source "$SRC/tools/lib/build.sh"
    SHARED_WRAP=(systemd-run --user --scope -q -p MemoryMax="${BUILD_MEM:-14G}")
    (cd "$SRC" && shared_cargo \
        --out i686-pc-windows-gnu/release/sa_hook.dll i686-pc-windows-gnu/release/sa-launcher.exe -- \
        build -q --release --target i686-pc-windows-gnu -p sa-launcher -p sa-hook &&
        shared_cargo --out release/satool release/sa-oracle -- \
        build -q --release -p sa-oracle-format -p sa-oracle) \
        || { echo "verify-all: build failed, nothing verified" >&2; exit 2; }
fi
OUT="$ROOT/target/verify-all/$TAG"
mkdir -p "$OUT"
# One worker per lane; each takes the next recording from a shared index file (flock).
echo 0 > "$OUT/next"
git -C "$SRC" rev-parse HEAD > "$OUT/head" 2>/dev/null
sha256sum "${E2E_BIN:-${CARGO_TARGET_DIR:-$SRC/target}/i686-pc-windows-gnu/release}/sa_hook.dll" > "$OUT/dll.sha256" 2>/dev/null
worker() {
    local lane=$1
    while :; do
        local i
        i=$(flock "$OUT/next" sh -c 'n=$(cat "$0"); echo $((n+1)) > "$0"; echo $n' "$OUT/next")
        [ "$i" -lt ${#RECS[@]} ] || break
        local rec=${RECS[$i]} name
        name=$(basename "$(dirname "$rec")")-$(basename "$rec" .sarec)
        LANE=$lane SA_ROOT="$ROOT" systemd-run --user --scope -q -p MemoryMax="${MEM:-6G}" \
            "$HERE/port-l2.sh" ports "$rec" --runs "plain rust" --tag "$TAG-$name" > "$OUT/$name.log" 2>&1
        local line
        line=$(grep -E '^(PASS|FAIL) \(c\)' "$OUT/$name.log" | tail -1)
        [ -n "$line" ] || line="FAIL (c) no comparison line (see $OUT/$name.log)"
        # SAVE-1: a recording that writes save files must write plain's bytes (port-l2 check (f)), except in
        # the stack-residue positions of the 1.0 save structures (ledger SAVE-1, tools/accept/save-diff.py
        # --mask): those differ whenever a save port's caller runs on Rust
        local fl d f
        fl=$(grep -E '^FAIL \(f\)' "$OUT/$name.log" | head -1)
        if [ -n "$fl" ]; then
            d="$SRC/target/e2e/lane-$lane/port-l2-$TAG-$name"
            line="FAIL save files differ: ${fl#FAIL }"
            for f in "$d"/rust.GTASAsf[1-8].b; do
                [ -f "$f" ] || continue
                python3 -I "$SRC/tools/accept/save-diff.py" "$d/plain.${f##*/rust.}" "$f" --mask > "$f.diff.txt" 2>&1
                if [ $? = 3 ]; then
                    line="$(grep -E '^(PASS|FAIL) \(c\)' "$OUT/$name.log" | tail -1); save files identical except stack residue ($(grep -o '[0-9]* differing bytes are residue' "$f.diff.txt"), ledger SAVE-1)"
                fi
            done
        fi
        grep -q -E '^PASS \(f\)' "$OUT/$name.log" && line="$line; save files byte-identical"
        echo "$name: $line" >> "$OUT/summary.txt"
    done
}
: > "$OUT/summary.txt"
for l in "${LANES[@]}"; do worker "$l" & done
wait
sort "$OUT/summary.txt"
! grep -q -v 'IDENTICAL' "$OUT/summary.txt"
