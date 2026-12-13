#!/usr/bin/env bash
# One root for the cargo build directories of every checkout (the main one and every agent worktree), one
# subdirectory per checkout, so the gate can clean them and /home does not fill with stale target/ trees.
# Source from bash; BUILD_ROOT = the checkout being built (set it before sourcing).
#
#   shared_cargo [--out FILE...] -- CARGO-ARGS...
#       runs `cargo CARGO-ARGS` with CARGO_TARGET_DIR=$SHARED_TARGET while holding $SHARED_TARGET.lock, then
#       copies each FILE (a path relative to the target dir, e.g. i686-pc-windows-gnu/release/sa_hook.dll)
#       into BUILD_ROOT/target/FILE before the lock is released
#       SHARED_WRAP=(CMD...) runs cargo under CMD (e.g. a systemd-run memory scope)
#   shared_clean DIR...         removes those subdirectories of $SHARED_TARGET (debug, wasm32-unknown-unknown)
#                               under the lock
#
# Why one subdirectory per checkout: cargo's unit hash for a workspace member is computed from the package path
# relative to the workspace root, so the same crate of two checkouts maps to the same artefacts, and freshness is
# decided by file mtimes. A checkout whose edited file is older than an artefact another checkout built from its
# own version of that file is then wrongly "fresh" and compiles against the other checkout's code (seen
# 2026-12-13: sa-core built by one worktree used for another). So builds stay per checkout, under one root
# (<main checkout>/target/shared/<checkout name>) that the gate cleans; the lock serialises the builds of one
# checkout, and each build copies its outputs into BUILD_ROOT/target where the e2e scripts read them.
# SA_SHARED_TARGET=DIR chooses another root, SA_SHARED_TARGET=off builds in BUILD_ROOT/target as before.

if [ "${SA_SHARED_TARGET:-}" = off ]; then
    SHARED_TARGET="${CARGO_TARGET_DIR:-$BUILD_ROOT/target}"
else
    # the main checkout: the parent of the common git directory every worktree shares
    SHARED_MAIN="$(cd "$(git -C "$BUILD_ROOT" rev-parse --path-format=absolute --git-common-dir 2> /dev/null || echo "$BUILD_ROOT/.git")/.." \
        && pwd)"
    SHARED_TARGET="${SA_SHARED_TARGET:-$SHARED_MAIN/target/shared}/$(basename "$BUILD_ROOT")"
fi

shared_cargo() {
    local outs=() f rc
    while [ $# -gt 0 ] && [ "$1" != -- ]; do
        [ "$1" = --out ] && shift
        outs+=("$1")
        shift
    done
    shift
    mkdir -p "$SHARED_TARGET"
    (
        flock 9
        CARGO_TARGET_DIR="$SHARED_TARGET" "${SHARED_WRAP[@]}" cargo "$@"
        rc=$?
        if [ $rc = 0 ] && [ "$SHARED_TARGET" != "$BUILD_ROOT/target" ]; then
            for f in "${outs[@]}"; do
                mkdir -p "$(dirname "$BUILD_ROOT/target/$f")"
                cp -f "$SHARED_TARGET/$f" "$BUILD_ROOT/target/$f.tmp" && mv -f "$BUILD_ROOT/target/$f.tmp" "$BUILD_ROOT/target/$f" || rc=1
            done
        fi
        exit $rc
    ) 9> "$SHARED_TARGET.lock"
}

shared_clean() {
    local d
    [ "$SHARED_TARGET" != "$BUILD_ROOT/target" ] || return 0
    (
        flock 9
        for d in "$@"; do rm -rf "${SHARED_TARGET:?}/$d"; done
    ) 9> "$SHARED_TARGET.lock"
}
