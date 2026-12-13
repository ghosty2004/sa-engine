#!/usr/bin/env bash
# One cargo build directory for every checkout (the main one and every agent worktree), to keep /home from
# filling with a full target/ per worktree. Source from bash; BUILD_ROOT = the checkout being built (set it before sourcing).
#
#   shared_cargo [--out FILE...] -- CARGO-ARGS...
#       runs `cargo CARGO-ARGS` with CARGO_TARGET_DIR=$SHARED_TARGET while holding $SHARED_TARGET.lock, then
#       copies each FILE (a path relative to the target dir, e.g. i686-pc-windows-gnu/release/sa_hook.dll)
#       into BUILD_ROOT/target/FILE before the lock is released
#       SHARED_WRAP=(CMD...) runs cargo under CMD (e.g. a systemd-run memory scope)
#   shared_clean DIR...         removes those subdirectories of $SHARED_TARGET (debug, wasm32-unknown-unknown)
#                               under the lock
#
# Why the lock and the copy: crates of different checkouts never share intermediate artefacts (cargo hashes the
# package path into them), but the final outputs (target/<triple>/release/sa_hook.dll, release/sa-oracle, ...)
# have one path for everybody. Every e2e script reads them from BUILD_ROOT/target, so each build copies its own
# outputs there while no other build can replace them. Cargo serialises builds in one directory anyway, so the
# lock costs no parallelism. SHARED_TARGET defaults to <main checkout>/target/shared; SA_SHARED_TARGET=DIR
# chooses another, SA_SHARED_TARGET=off builds in BUILD_ROOT/target as before.

if [ "${SA_SHARED_TARGET:-}" = off ]; then
    SHARED_TARGET="${CARGO_TARGET_DIR:-$BUILD_ROOT/target}"
else
    SHARED_TARGET="${SA_SHARED_TARGET:-${BUILD_ROOT%%/.claude/worktrees/*}/target/shared}"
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
