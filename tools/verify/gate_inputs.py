#!/usr/bin/env python3
"""Which cargo steps of the writer gate can see a change since BASE (tools/verify/writer-gate.sh).

  gate_inputs.py BASE STEP=PKG[,PKG...]...   one line per step: `STEP run` or `STEP skip REASON`

A cargo step builds / tests the dependency closure of its packages (`cargo metadata`: every dependency kind and
platform, so the closure is a superset). Its inputs are the files of those packages plus what any crate may read
outside its own directory: catalog/ (include_str!, tests reading the catalogue), the workspace Cargo files and
.cargo/, the toolchain files. A changed file under docs/, tools/, .githooks/ or a top-level *.md is read by no
crate (no include_str!, build script or test opens them; samp-rs reads only its own docs/). So a step is skipped
when every file changed since BASE (committed, staged, unstaged or untracked) is one of those, or belongs to a
package outside the step's closure. BASE (the merge-base with master) passed the full gate when it was integrated;
the skipped step's result on HEAD is then the one it had on BASE. STEP=all stands for every workspace member.
"""
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
NONBUILD = ("docs/", "tools/", ".githooks/")


def changed(base):
    def git(*a):
        return subprocess.run(["git", *a], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\n")

    files = git("diff", "--name-only", "--no-renames", base) + git("ls-files", "--others", "--exclude-standard")
    return sorted({f for f in files if f})


def closure(meta, roots):
    pkgs = {p["id"]: p for p in meta["packages"]}
    names = {p["name"]: p["id"] for p in meta["packages"] if p["source"] is None}
    deps = {n["id"]: [d["pkg"] for d in n["deps"]] for n in meta["resolve"]["nodes"]}
    todo = list(meta["workspace_members"]) if roots == ["all"] else [names[r] for r in roots]
    seen = set()
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        todo += deps.get(i, [])
    # path packages only (registry crates do not change with the branch)
    return {str(pathlib.Path(pkgs[i]["manifest_path"]).parent.relative_to(ROOT)) + "/"
            for i in seen if pkgs[i]["source"] is None}


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    files = changed(sys.argv[1])
    meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--offline"], cwd=ROOT,
                                     capture_output=True, text=True, check=True).stdout)
    local = sorted({str(pathlib.Path(p["manifest_path"]).parent.relative_to(ROOT)) + "/"
                    for p in meta["packages"] if p["source"] is None}, key=len, reverse=True)
    build = [f for f in files if not (f.startswith(NONBUILD) or ("/" not in f and f.endswith(".md")))]
    for arg in sys.argv[2:]:
        step, roots = arg.split("=", 1)
        mine = closure(meta, roots.split(","))
        hits = []
        for f in build:
            owner = next((d for d in local if f.startswith(d)), None)
            # a file of no package (catalog/, Cargo files, .cargo/, toolchain, ...) may reach every step
            if owner is None or owner in mine:
                hits.append(f)
        if hits:
            print(f"{step} run")
        else:
            print(f"{step} skip no input changed since the base ({len(files)} changed files, none in its "
                  f"{len(mine)} packages, catalog/ or the Cargo / toolchain files)")


if __name__ == "__main__":
    main()
