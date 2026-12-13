#!/usr/bin/env python3
"""Per-hook L2 / split evidence for whole unverified batches, automated (docs/verify/HOWTO.md §4.3-4.6).

  batch-l2.py plan BATCH|@FILE...           the hooks of those batches and the run kind of each (below);
                                            writes target/verify/batch-l2/plan.tsv
  batch-l2.py run REC LANE [--kind K] [--chunk N] [--only 0xA,...]
                                            port-l2.sh over the planned hooks of kind K (l2 | heap | split)
                                            that still lack evidence and were not run on REC yet, in lists
                                            of at most N hooks (no two of one name: results.tsv keys by name);
                                            a list whose run does not reach the end frame is halved and re-run
                                            until the hook that stops it is alone (verdict CRASH); every
                                            hook's result is appended to target/verify/batch-l2/results.tsv
  batch-l2.py report [--batches]            per-hook verdict over every recording (and per batch: promotable
                                            under HOWTO §4.6 or what is missing)
  batch-l2.py setkind KIND 0xA[,0xB...]    run those hooks as KIND from now on (an in-process double run that
                                            cannot work, e.g. a cache holding stack addresses: split)
  batch-l2.py forget 0xA[,0xB...]           drop the recorded results of those hooks (after a port fix: re-run them)
  batch-l2.py reparse                       re-read every recorded run directory (after a parser change)
  batch-l2.py promote BATCH...              HOWTO §4.6 step 6 for batches `report --batches` marks PROMOTE: `unverified`
                                            leaves the hand-written attributes, generated AI hooks leave
                                            tools/gen/ai_patterns_unverified.txt, gen2 hooks join patterns_verified.txt
                                            (regenerate both generators afterwards); catalog/state.csv gets L2 / L3
                                            for the rows with evidence (progress.py set), NOCALLS rows keep their state
  batch-l2.py record                        queue.py statuses: L2 for every hook with evidence (bulk)
  batch-l2.py plan-hooks @FILE...           plan registered hooks by address, verified ones too (batch column
                                            `verified`): the per-hook sweep for the `implemented` / `L1` rows of
                                            the default set; every row split, route L3-only l3
  batch-l2.py promote-hooks [@FILE]         catalog/state.csv L2 / L3 for the planned verified hooks with evidence
                                            (no source change: they are in the default set already)

Run kinds (from the queue row; a writer's `route` is a hint, the hazards decide how it can run; route
L1-pure rows run as l2 too: an L2 result is evidence, `sa-oracle l1` stays the route for those without calls):
  split  route split, hazards uninit-locals / stack-residue, a destroyer / allocator by name (an in-process
         double run frees or allocates twice), or a function that is not idempotent by name (Load*, Init*,
         Update*, Process*, Generate*, Create*, SetUp*, Exit*, *PluginAttach: a second run in the same process
         sees the stream position, pool slot, script IP or plugin offset the first one left behind; verified
         hooks carry hazards `none`, so the hazards alone do not catch them): `--runs "plain split"`,
         SPLIT_STACKFILL=4096
  l3     route L3-only (whole-frame and init functions, no usable double run): hook-off evidence,
         `run REC LANE --kind l3` = l3.sh --rust LIST --fixed verified --hookoff all (verdict HOOKOFF-PASS)
  heap   hazards heap-writes: `--runs "plain l2 l2all"` with the list as --window-all (heap arena watched)
  l2     everything else (L3-only rows too: their L2 run is tried, hook-off is the fallback)
A hook whose run of its kind stopped on its own (verdict CRASH: crash or timeout with the hook alone in the list)
moves on: l2 / heap -> split, split -> l3. `plan` / `plan-hooks` apply the CRASH history of results.tsv (and of
the results.tsv files in BL2_HISTORY, colon-separated, e.g. an earlier sweep's) and `run` moves a hook as soon as
it is isolated, so later recordings do not halve a list down to it again; a hook with a CRASH of the kind being
run (e.g. after `setkind` back) runs in a list of its own instead of stopping a shared one.

A hook has evidence when one recording gave port-l2's `(a)` PASS (>= L2_MAX cases or every call, 0 mismatches,
0 undeclared writes) or a split PASS / PASS-FP with 0 undeclared, and no recording gave a mismatch. A hook that
got no call on any of the 13 recordings needs none (HOWTO §4.6: "every row that has calls"). A recording whose INF-10
coverage (`tools/e2e/inf10-coverage.sh --name REC --no-blocks`: catalog/raw/coverage-REC.csv of this checkout or
of the data checkout) shows no call of a hook is not run for it and counts as NOCALLS for it.
Env: SA_ROOT (data checkout), L2_MAX (default 200, as VERIFIER-11), L2_PER_FRAME (2), SPLIT_PER_FRAME (20), RUN_TIMEOUT
(default 3000 s: an L2 run snapshots the static window for every case), BL2_EXTRA_RECS (candidate recordings outside
the corpus, `:`-separated .sarec paths named by their stem; their INF-10 coverage must be made first).
"""
import csv
import os
import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(HERE))
import importlib.util  # noqa: E402

# tools/verify/queue.py (the queue rows, recording names, status file); loaded by path, `queue` is a stdlib name
_spec = importlib.util.spec_from_file_location("verify_queue", HERE / "queue.py")
vqueue = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(vqueue)

OUT = ROOT / "target/verify/batch-l2"
PLAN = OUT / "plan.tsv"
RESULTS = OUT / "results.tsv"
RFIELDS = ["tag", "rec", "kind", "addr", "name", "batch", "calls", "cases", "mismatches", "undeclared", "verdict"]
DESTROY = re.compile(r"Destruct|Destroy|Delete|Remove|Shutdown|~|deleting|operator delete|::Free|Release|Clear",
                     re.I)
ALLOC = re.compile(r"operator new|::New\b|Alloc|Create|Constructor|Initialise|Init\b|Load", re.I)
# not idempotent by name (the method, template arguments dropped): see "Run kinds" above
NONIDEM = re.compile(r"^(Load|Init|Update|Process|Generate|Create|SetUp|Exit)|PluginAttach")
# the next kind for a hook whose run of one kind stopped on its own
ESCALATE = {"l2": "split", "heap": "split", "split": "l3"}
PFIELDS = ["address", "name", "batch", "route", "hazards", "kind"]
GOOD = ("PASS", "PASS-FP", "HOOKOFF-PASS")
# no verdict from that run (spool quota reached before the hook was sampled, no split report): run it again
RETRY = ("QUOTA", "NOREPORT")


def sa_root():
    return pathlib.Path(os.environ.get("SA_ROOT") or str(pathlib.Path.home() / "sa-engine"))


def recordings():
    """name -> path of the corpus recordings (verify-all's set: corpus/ and corpus2/), plus BL2_EXTRA_RECS
    (`:`-separated .sarec paths, named by their stem: candidate recordings not in the corpus yet)."""
    root = sa_root()
    out = {vqueue.GROVE: root / "target/e2e/lane-2/inf4/rec.sarec"}
    for d in ("corpus", "corpus2"):
        for p in sorted((root / "target/e2e" / d).glob("*.sarec")):
            out[p.stem] = p
    for x in filter(None, os.environ.get("BL2_EXTRA_RECS", "").split(":")):
        p = pathlib.Path(x).resolve()
        out[p.stem] = p
    return out


def uncalled():
    """addr -> recordings whose INF-10 coverage (catalog/raw/coverage-NAME.csv of this checkout or the data
    checkout; ports on the original) shows no call of it: those recordings are not run for the hook."""
    files = {}
    for raw in (sa_root() / "catalog/raw", ROOT / "catalog/raw"):
        for p in raw.glob("coverage-*.csv"):
            files[p.name] = p
    out = {}
    recs = recordings()
    for name, p in files.items():
        rec = name[len("coverage-"):-len(".csv")]
        if rec not in recs:
            continue
        # only armed entries have a row: a function without one has no coverage verdict
        for r in csv.DictReader(p.open()):
            if int(r.get("hits") or 0) == 0:
                out.setdefault(int(r["address"], 16), set()).add(rec)
    return lambda a: out.get(a, set())


def method(name):
    """The method part of a catalogue name: `CShadows::Cast<CPtrList<CPhysical*>>` -> `Cast`."""
    while True:
        n = re.sub(r"<[^<>]*>", "", name)
        if n == name:
            return n.split("::")[-1]
        name = n


def stopped():
    """addr -> the kinds whose run stopped with the hook alone in the list (verdict CRASH), from results.tsv and
    the results.tsv files named in BL2_HISTORY (colon-separated)."""
    out = {}
    files = [RESULTS] + [pathlib.Path(x) for x in os.environ.get("BL2_HISTORY", "").split(":") if x]
    for p in files:
        for r in read_tsv(p):
            if r["verdict"] == "CRASH":
                out.setdefault(int(r["addr"], 16), set()).add(r["kind"])
    return out


def escalate(kind, crashed):
    """`kind`, moved past every kind the hook already stopped in (l3 is the last one)."""
    while kind in crashed and kind in ESCALATE:
        kind = ESCALATE[kind]
    return kind


def kind_of(r, crashed=()):
    haz = {x.strip() for x in r["hazards"].split(",")}
    if r["route"] == "L3-only":
        return "l3"
    if r["route"] == "split" or haz & {"uninit-locals", "stack-residue"} or DESTROY.search(r["name"]) \
            or (ALLOC.search(r["name"]) and "heap-writes" in haz) or NONIDEM.search(method(r["name"])):
        return escalate("split", crashed)
    if "heap-writes" in haz:
        return escalate("heap", crashed)
    return escalate("l2", crashed)


def read_tsv(p):
    if not p.exists():
        return []
    return list(csv.DictReader(p.open(), delimiter="\t"))


def write_tsv(p, rows, fields, append=False):
    p.parent.mkdir(parents=True, exist_ok=True)
    new = not p.exists() or not append
    with p.open("a" if append else "w") as f:
        w = csv.DictWriter(f, fields, delimiter="\t", lineterminator="\n", extrasaction="ignore")
        if new:
            w.writeheader()
        w.writerows(rows)


def plan(args):
    want = []
    for a in args:
        want += [x.strip() for x in pathlib.Path(a[1:]).read_text().split()] if a.startswith("@") else [a]
    want = set(want)
    rows = [r for r in csv.DictReader(vqueue.QUEUE.open()) if r["batch"] in want]
    missing = want - {r["batch"] for r in rows}
    if missing:
        sys.exit(f"batch-l2: not in the queue: {', '.join(sorted(missing))}")
    crashed = stopped()
    out = [dict(r, kind=kind_of(r, crashed.get(int(r["address"], 16), ()))) for r in rows]
    write_tsv(PLAN, out, PFIELDS)
    n = {}
    for r in out:
        n[r["kind"]] = n.get(r["kind"], 0) + 1
    print(f"batch-l2: {len(out)} hooks in {len(want)} batches: " + ", ".join(f"{k} {v}" for k, v in sorted(n.items())))


def plan_hooks(args):
    """Plan registered hooks by address (`@FILE`: one 0x address per line, `#` comments), verified ones too:
    their batch column is `verified` (an unverified hook keeps its batch id). Every row runs as split, route
    L3-only as l3 (the VERIFY-PROMOTE-1 choice for L2 rows)."""
    want = set()
    for a in args:
        for k in hookattrs_items(a):
            want.add(int(k, 16))
    rows, seen = [], set()
    crashed = stopped()
    for h in vqueue.hookattrs.hooks(ROOT):
        if h["addr"] not in want or h["addr"] in seen:
            continue
        seen.add(h["addr"])
        r = {"address": f"0x{h['addr']:X}", "name": h["name"], "batch": h.get("unverified") or "verified",
             "route": h.get("route", ""), "hazards": h.get("hazards", "none") or "none"}
        r["kind"] = "l3" if r["route"] == "L3-only" else escalate("split", crashed.get(h["addr"], ()))
        rows.append(r)
    missing = want - seen
    if missing:
        sys.exit(f"batch-l2: not a registered hook: {', '.join(f'0x{a:X}' for a in sorted(missing))}")
    write_tsv(PLAN, rows, PFIELDS)
    n = {}
    for r in rows:
        n[r["kind"]] = n.get(r["kind"], 0) + 1
    print(f"batch-l2: {len(rows)} hooks: " + ", ".join(f"{k} {v}" for k, v in sorted(n.items())))


def hookattrs_items(value):
    return list(vqueue.hookattrs.list_items(value))


def promote_hooks(args):
    """Verified hooks (batch `verified` in the plan) with L2 / L3 evidence in verdicts.tsv: catalog/state.csv
    gets L2 / L3 (progress.py set); a row already at that state or above is left alone. Only the addresses of
    `@FILE` when given. Nothing changes in the sources: the hooks are in the default set already."""
    only = set()
    for a in args:
        only |= {int(k, 16) for k in hookattrs_items(a)}
    rank = {"L2": 1, "L3": 2}
    state = {int(r["address"], 16): r["state"] for r in csv.DictReader((ROOT / "catalog/state.csv").open())}
    n = {}
    for r in read_tsv(OUT / "verdicts.tsv"):
        a = int(r["address"], 16)
        if r["batch"] != "verified" or r["verdict"] not in rank or (only and a not in only):
            continue
        if rank.get(state.get(a, ""), 0) >= rank[r["verdict"]]:
            continue
        subprocess.run([sys.executable, "-I", str(ROOT / "tools/catalog/progress.py"), "set", r["address"],
                        r["verdict"], f"batch-l2 per-hook evidence (verified hook): {r['evidence']}"], check=True,
                       cwd=ROOT, stdout=subprocess.DEVNULL)
        n[r["verdict"]] = n.get(r["verdict"], 0) + 1
    print("batch-l2: verified hooks promoted: " + (", ".join(f"{k} {v}" for k, v in sorted(n.items())) or "none"))


def verdicts():
    """addr -> {rec: result row} (the last run of each hook on each recording counts; only runs of the
    hook's planned kind: `setkind` drops the results of the kind it replaces)."""
    kind = {r["address"].upper(): r["kind"] for r in read_tsv(PLAN)}
    out = {}
    for r in read_tsv(RESULTS):
        k = kind.get(r["addr"].upper())
        if k and r["kind"] != k:
            continue
        out.setdefault(r["addr"].upper(), {})[r["rec"]] = r
    return out


def summary(per_rec, nrecs, nocall=()):
    """(verdict, evidence) of one hook from its per-recording results; `nocall`: recordings whose coverage
    shows no call of the hook (not run, they count as NOCALLS)."""
    rs = list(per_rec.values())
    bad = [r for r in rs if r["verdict"] in ("MISMATCH", "FAIL")]
    if bad:
        r = bad[0]
        return "MISMATCH", f"{r['tag']} ({r['rec']}) {r['kind']} {r['verdict']} {r['cases']} cases {r['mismatches']} mismatches"
    good = [r for r in rs if r["verdict"] in GOOD]
    und = [r for r in rs if r["verdict"] == "UNDECL"]
    if und:
        # an undeclared write on any recording is a finding (PLAN §5 L2: read/write sets identical)
        return "open", f"UNDECL on {', '.join(r['rec'] for r in und)}"
    if good:
        r = max(good, key=lambda r: int(r["cases"] or 0))
        if r["verdict"] == "HOOKOFF-PASS":
            return "L3", f"{r['tag']} ({r['rec']}) on Rust on top of the verified set and hook-off: MATCH"
        what = "split" if r["kind"] == "split" else "L2"
        return "L2", (f"{r['tag']} ({r['rec']}) {what} {r['verdict']} {r['cases']} cases of {r['calls'] or '?'} calls "
                      f"0 mismatches 0 undeclared")
    # several recordings together reach the case count (each one sampled every call it could)
    few = [r for r in rs if r["verdict"] == "FEW"]
    if few and sum(int(r["cases"] or 0) for r in few) >= int(os.environ.get("L2_MAX", "200")):
        return "L2", "; ".join(f"{r['tag']} ({r['rec']}) {r['cases']} cases" for r in few) + \
            " (L2 0 mismatches 0 undeclared, together >= L2_MAX cases)"
    if len(set(per_rec) | set(nocall)) >= nrecs and all(r["verdict"] in ("NOCALLS", "NOCASES") for r in rs):
        return "NOCALLS", f"no call on any of the {nrecs} recordings" + (
            f" ({len(set(nocall) - set(per_rec))} by their INF-10 coverage)" if set(nocall) - set(per_rec) else "")
    # an L3-only hook's calls are known only from the INF-10 coverage files (pause-restart, grove walk): a
    # hook that is called in none of them and matched with hook-off there has no call to compare
    if rs and all(r["kind"] == "l3" and r["verdict"] == "NOCALLS" for r in rs):
        return "NOCALLS", f"{rs[0]['tag']}: hook-off MATCH; no call in the INF-10 coverage of any covered recording"
    opens = sorted({r["verdict"] for r in rs if r["verdict"] not in ("NOCALLS", "NOCASES")})
    return "open", ",".join(opens) or f"run on {len(set(per_rec) | set(nocall))} of {nrecs} recordings"


def parse_run(outdir, kind, tag, rec, hooks):
    """Per-hook result rows of one port-l2.sh run directory."""
    res = {r["addr"].upper(): r for r in read_tsv(outdir / "results.tsv")}
    log = (outdir / "summary.txt").read_text() if (outdir / "summary.txt").exists() else ""
    reached = {"l2": "PASS l2 reached the end frame" in log, "split": "PASS splitr reached the end frame" in log
               and "PASS splito reached the end frame" in log}
    reached["heap"] = reached["l2"] and "PASS l2all reached the end frame" in log
    ok = reached["split" if kind == "split" else kind]
    # past the spool quota nothing is sampled: a hook without cases then has no verdict on this recording
    quota = "spool quota reached" in log
    split = {}
    rep = outdir / "split-report.txt"
    if rep.exists():
        for line in rep.read_text().splitlines():
            f = line.split()
            if len(f) >= 4 and f[0] == "SPLIT":
                kv = dict(x.split("=", 1) for x in f[4:] if "=" in x)
                split[int(f[2], 16)] = (f[1], kv.get("undeclared_cases", ""), kv.get("compared", ""),
                                        kv.get("plain_cases", ""), kv.get("mismatches", ""))
    rows = []
    for h in hooks:
        a = int(h["address"], 16)
        r = res.get(f"0X{a:X}") or res.get(f"{a}") or {}
        row = {"tag": tag, "rec": rec, "kind": kind, "addr": h["address"].upper().replace("0X", "0x"), "name": h["name"],
               "batch": h["batch"], "calls": r.get("calls", ""), "cases": r.get("cases", ""),
               "mismatches": r.get("mismatches", ""), "undeclared": r.get("undeclared_cases", "")}
        if kind == "split":
            v, und, cases, calls, mism = split.get(a, ("NOCASES", "", "", "", ""))
            row.update(cases=cases, undeclared=und, calls=calls, mismatches=mism)
            if v in GOOD and und not in ("", "0"):
                v = "UNDECL"
            elif v == "FAIL":
                v = "MISMATCH"
            row["verdict"] = v if ok or v == "MISMATCH" else "CRASH"
            if quota and v in ("NOCASES", "COUNT"):
                # the two runs stop sampling at different calls: their case counts differ for that reason
                row["verdict"] = "QUOTA"
            elif ok and not split:
                # split-report produced nothing (killed, e.g. by the memory cap on large spools)
                row["verdict"] = "NOREPORT"
        else:
            v = r.get("l2", "norun")
            if v == "FAIL":
                if (r.get("mismatches") or "0") != "0":
                    v = "MISMATCH"
                elif (r.get("undeclared_cases") or "0") != "0":
                    v = "UNDECL"
                else:
                    v = "FEW"
            if not ok and v != "MISMATCH":
                v = "CRASH"
            row["verdict"] = v
        rows.append(row)
    return ok, rows


def port_l2(hooks, kind, recpath, lane, tag):
    lst = OUT / "lists" / f"{tag}.txt"
    lst.parent.mkdir(parents=True, exist_ok=True)
    lst.write_text("".join(h["address"] + "\n" for h in hooks))
    env = dict(os.environ, LANE=str(lane), SA_ROOT=str(sa_root()), L2_SPOOL_MAX=os.environ.get("L2_SPOOL_MAX", "1G"),
               L2_MAX=os.environ.get("L2_MAX", "200"), L2_PER_FRAME=os.environ.get("L2_PER_FRAME", "2"),
               RUN_TIMEOUT=os.environ.get("RUN_TIMEOUT", "3000"))
    cmd = [str(ROOT / "tools/e2e/port-l2.sh"), f"@{lst}", str(recpath), "--tag", tag]
    if kind == "split":
        cmd += ["--runs", "plain split"]
        env.setdefault("SPLIT_STACKFILL", "4096")
        env.setdefault("SPLIT_PER_FRAME", "20")
    elif kind == "heap":
        cmd += ["--runs", "plain l2", "--window-all", f"@{lst}"]
        env.setdefault("L2_SPOOL_DISCARD", "1")
    else:
        cmd += ["--runs", "plain l2"]
        env.setdefault("L2_SPOOL_DISCARD", "1")
    log = OUT / "logs" / f"{tag}.log"
    log.parent.mkdir(parents=True, exist_ok=True)
    with log.open("w") as f:
        subprocess.run(["systemd-run", "--user", "--scope", "-q", "-p", f"MemoryMax={os.environ.get('MEM', '6G')}"]
                       + cmd, env=env, stdout=f, stderr=subprocess.STDOUT, cwd=ROOT)
    outdir = ROOT / f"target/e2e/lane-{lane}/port-l2-{tag}"
    ok, rows = parse_run(outdir, kind, tag, recpath.stem if recpath.stem != "rec" else vqueue.GROVE, hooks)
    # the binary spools are only needed for the split report (already written): bounded disk use
    for p in outdir.glob("*.spool"):
        p.unlink()
    for p in outdir.glob("*.trace"):
        if p.name != "plain.trace":
            p.unlink()
    return ok, rows


def l3_hookoff(hooks, recname, recpath, lane, tag):
    """L3-only hooks: the list on Rust on top of the verified set, then each one back on the original alone
    (tools/e2e/l3.sh --hookoff all). A hook that the recording's INF-10 coverage shows uncalled is NOCALLS."""
    rep = OUT / "l3" / f"{tag}.txt"
    rep.parent.mkdir(parents=True, exist_ok=True)
    rep.unlink(missing_ok=True)
    addrs = ",".join(h["address"] for h in hooks)
    env = dict(os.environ, LANE=str(lane), SA_ROOT=str(sa_root()), L3_REPORT_COPY=str(rep),
               SA_UNVERIFIED=",".join(sorted({h["batch"] for h in hooks} - {"verified"})))
    log = OUT / "logs" / f"{tag}.log"
    log.parent.mkdir(parents=True, exist_ok=True)
    with log.open("w") as f:
        subprocess.run(["systemd-run", "--user", "--scope", "-q", "-p", f"MemoryMax={os.environ.get('MEM', '6G')}",
                        str(ROOT / "tools/e2e/l3.sh"), "--rec", str(recpath), "--rust", addrs, "--fixed", "verified",
                        "--hookoff", "all"], env=env, stdout=f, stderr=subprocess.STDOUT, cwd=ROOT)
    text = rep.read_text() if rep.exists() else ""
    off = {}
    for m in re.finditer(r"^HOOKOFF (.*) back on the original, rest on Rust: (MATCH|DIVERGED)", text, re.M):
        off[m.group(1)] = m.group(2)
    culprits = re.findall(r"^CULPRIT (.*)$", text, re.M)
    nocall = uncalled()
    rows = []
    for h in hooks:
        a = int(h["address"], 16)
        v = off.get(h["name"])
        if v == "MATCH":
            v = "NOCALLS" if recname in nocall(a) else "HOOKOFF-PASS"
        elif v == "DIVERGED":
            v = "MISMATCH"
        else:
            v = "MISMATCH" if any(h["name"] in c for c in culprits) else "CRASH"
        rows.append({"tag": tag, "rec": recname, "kind": "l3", "addr": h["address"], "name": h["name"],
                     "batch": h["batch"], "calls": "", "cases": "", "mismatches": "", "undeclared": "", "verdict": v})
    return bool(off), rows


def nested(hooks, depth=3):
    """addr -> the other hooks of the list it reaches within `depth` calls (catalog/callgraph.csv). A hook
    called from another one in the same split list sees the outer Rust port's stack layout in splitr only:
    its inputs differ (DIVERGED) or its call count does (COUNT), so such pairs go to different lists."""
    edges = {}
    for r in csv.DictReader((ROOT / "catalog/callgraph.csv").open()):
        if r["kind"] in ("call", "tailcall"):
            edges.setdefault(int(r["caller"], 16), set()).add(int(r["callee"], 16))
    mine = {int(h["address"], 16) for h in hooks}
    out = {}
    for a in mine:
        seen, front = set(), {a}
        for _ in range(depth):
            front = {c for f in front for c in edges.get(f, ())} - seen
            seen |= front
        out[a] = (seen & mine) - {a}
    return out


def chunks(hooks, n):
    """Lists of at most n hooks, no name twice in one list, no hook together with one it calls (nested())."""
    reach = nested(hooks)
    out = []
    for h in hooks:
        a = int(h["address"], 16)
        for c in out:
            if len(c) < n and all(x["name"] != h["name"] for x in c) and \
                    not any(int(x["address"], 16) in reach[a] or a in reach[int(x["address"], 16)] for x in c):
                c.append(h)
                break
        else:
            out.append([h])
    return out


def setkind(kind, addrs):
    rows = read_tsv(PLAN)
    for r in rows:
        if int(r["address"], 16) in addrs:
            r["kind"] = kind
    write_tsv(PLAN, rows, PFIELDS)


def run(args):
    import argparse
    ap = argparse.ArgumentParser(prog="batch-l2.py run")
    ap.add_argument("rec")
    ap.add_argument("lane", type=int)
    ap.add_argument("--kind", default="l2", choices=("l2", "heap", "split", "l3"))
    ap.add_argument("--chunk", type=int, default=150)
    ap.add_argument("--only", default="")
    ap.add_argument("--subset", default="", help="@FILE or 0xA,...: only these planned hooks, skipping as usual "
                    "(those with evidence, uncalled on REC): one lane per part of a plan")
    ap.add_argument("--rerun", action="store_true", help="also hooks already run on this recording")
    o = ap.parse_args(args)
    recs = recordings()
    rec = o.rec if o.rec in recs else pathlib.Path(o.rec).stem
    if rec not in recs:
        sys.exit(f"batch-l2: unknown recording {o.rec} (one of {', '.join(recs)})")
    v = verdicts()
    nocall = uncalled()
    only = {int(x, 16) for x in o.only.split(",") if x}
    subset = {int(x, 16) for x in hookattrs_items(o.subset)} if o.subset else None
    todo = []
    for h in read_tsv(PLAN):
        a = int(h["address"], 16)
        if only and a not in only:
            continue
        if subset is not None and a not in subset:
            continue
        if h["kind"] != o.kind:
            continue
        per = v.get(h["address"].upper(), {})
        if not only and summary(per, len(recs), nocall(a))[0] in ("L2", "L3", "MISMATCH"):
            continue
        if rec in per and per[rec]["kind"] == o.kind and per[rec]["verdict"] not in RETRY and not o.rerun:
            continue
        if rec in nocall(a) and not only:
            continue
        todo.append(h)
    print(f"batch-l2: {len(todo)} {o.kind} hooks on {rec}, lane {o.lane}", flush=True)
    if o.kind == "l3":
        if todo:
            tag = f"bl3-{rec}-{os.getpid()}"
            ok, rows = l3_hookoff(todo, rec, recs[rec], o.lane, tag)
            print(f"batch-l2: {tag}: {len(todo)} hooks, {'report' if ok else 'NO REPORT'}; "
                  f"{sum(1 for r in rows if r['verdict'] == 'HOOKOFF-PASS')} hook-off pass", flush=True)
            write_tsv(RESULTS, rows, RFIELDS, append=True)
        return
    # a hook that already stopped a run of this kind on its own runs alone: it would stop a shared list again
    crashed = stopped()
    alone = [h for h in todo if o.kind in crashed.get(int(h["address"], 16), ())]
    queue_ = [[h] for h in alone] + chunks([h for h in todo if h not in alone], o.chunk)
    n = 0
    while queue_:
        c = queue_.pop(0)
        n += 1
        tag = f"bl2-{o.kind}-{rec}-{os.getpid()}-{n}"
        ok, rows = port_l2(c, o.kind, recs[rec], o.lane, tag)
        good = sum(1 for r in rows if r["verdict"] in GOOD)
        print(f"batch-l2: {tag}: {len(c)} hooks, {'end frame' if ok else 'STOPPED'}; "
              f"{good} pass, {sum(1 for r in rows if r['verdict'] == 'MISMATCH')} mismatch", flush=True)
        if not ok and len(c) > 1:
            # keep the verdicts the stopped run still proves (mismatches), halve the rest and re-run
            write_tsv(RESULTS, [r for r in rows if r["verdict"] == "MISMATCH"], RFIELDS, append=True)
            rest = [h for h, r in zip(c, rows) if r["verdict"] != "MISMATCH"]
            k = len(rest) // 2
            queue_[:0] = [x for x in (rest[:k], rest[k:]) if x]
            continue
        write_tsv(RESULTS, rows, RFIELDS, append=True)
        if not ok and len(c) == 1 and rows[0]["verdict"] == "CRASH" and o.kind in ESCALATE:
            # stopped on its own: the next kind from now on (this recording and every later one)
            setkind(ESCALATE[o.kind], {int(c[0]["address"], 16)})
            print(f"batch-l2: {c[0]['address']} {c[0]['name']}: CRASH as {o.kind}, planned as {ESCALATE[o.kind]} now",
                  flush=True)
        # the hooks the spool quota cut off go again in a list of their own (shorter: the run made progress)
        cut = [h for h, r in zip(c, rows) if r["verdict"] == "QUOTA"]
        if cut and len(cut) < len(c):
            queue_.append(cut)


def report(args):
    recs = recordings()
    v = verdicts()
    nocall = uncalled()
    plan_ = read_tsv(PLAN)
    rows = []
    for h in plan_:
        verdict, ev = summary(v.get(h["address"].upper(), {}), len(recs), nocall(int(h["address"], 16)))
        rows.append(dict(h, verdict=verdict, evidence=ev,
                         recs=" ".join(sorted(k for k, r in v.get(h["address"].upper(), {}).items()
                                              if r["verdict"] not in ("NOCALLS", "NOCASES")))))
    write_tsv(OUT / "verdicts.tsv", rows, ["address", "name", "batch", "route", "hazards", "kind", "verdict",
                                            "evidence", "recs"])
    n = {}
    for r in rows:
        n[r["verdict"]] = n.get(r["verdict"], 0) + 1
    print("batch-l2: " + ", ".join(f"{k} {c}" for k, c in sorted(n.items())) + f" -> {OUT / 'verdicts.tsv'}")
    if "--batches" in args:
        st = {int(r["address"], 16): r["status"] for r in csv.DictReader(vqueue.QUEUE.open())}
        by = {}
        for r in rows:
            by.setdefault(r["batch"], []).append(r)
        for b, rs in sorted(by.items()):
            miss = [r for r in rs if r["verdict"] not in ("L2", "L3", "NOCALLS")
                    and st.get(int(r["address"], 16)) != "L1"]
            print(f"{b}\t{'PROMOTE' if not miss else 'missing ' + str(len(miss))}\t"
                  + " ".join(f"{r['address']}:{r['verdict']}" for r in miss[:8]))


def record(args):
    rows = [r for r in read_tsv(OUT / "verdicts.tsv") if r["verdict"] in ("L2", "L3")]
    st = vqueue.read_status()
    import datetime
    today = datetime.date.today().isoformat()
    for r in rows:
        a = int(r["address"], 16)
        # an L3-only row keeps the queue status L3-batch; its evidence names the hook-off run
        st[a] = {"address": f"0x{a:X}", "batch": r["batch"], "status": "L2" if r["verdict"] == "L2" else "L3-batch",
                 "date": today,
                 "evidence": f"batch-l2: {r['evidence']}"}
    vqueue.write_status(st)
    print(f"batch-l2: {len(rows)} hooks -> L2")
    return vqueue.gen()


def promote(batches):
    verd = {}
    for r in read_tsv(OUT / "verdicts.tsv"):
        verd.setdefault(r["batch"], []).append(r)
    st = {int(r["address"], 16): r["status"] for r in csv.DictReader(vqueue.QUEUE.open())}
    ai_file = ROOT / "tools/gen/ai_patterns_unverified.txt"
    gen2_file = ROOT / "tools/gen/patterns_verified.txt"
    ai_drop, gen2_add, n = set(), [], 0
    for b in batches:
        rows = verd.get(b)
        if not rows:
            sys.exit(f"batch-l2: {b}: no verdicts")
        miss = [r for r in rows if r["verdict"] not in ("L2", "L3", "NOCALLS") and st.get(int(r["address"], 16)) != "L1"]
        if miss:
            sys.exit(f"batch-l2: {b}: not promotable ({len(miss)} rows without evidence)")
        hooks = {h["addr"]: h for h in vqueue.hookattrs.hooks(ROOT) if h.get("unverified") == b}
        for r in rows:
            a = int(r["address"], 16)
            h = hooks[a]
            path = ROOT / h["file"]
            text = path.read_text()
            if "Generated by `tools/gen/ai_patterns.py`" in text[:300]:
                ai_drop.add(a)
            elif "Generated by" in text[:300]:
                gen2_add.append(f"0x{a:X}  # {r['name']} ({b}, {r['verdict']})")
            else:
                lines = text.split("\n")
                i = h["line"] - 1
                pat = re.compile(r'\s*unverified\s*=\s*"%s"\s*,?' % re.escape(b))
                for j in range(i, min(i + 6, len(lines))):
                    if pat.search(lines[j]):
                        new = pat.sub(" ", lines[j], count=1)
                        new = re.sub(r",\s*\)\]", ")]", new)
                        new = re.sub(r"\(\s+", "(", new).rstrip()
                        if new.strip() == "":
                            del lines[j]
                        else:
                            # keep the attribute's indentation and single spaces
                            lead = len(lines[j]) - len(lines[j].lstrip())
                            lines[j] = lines[j][:lead] + re.sub(r"\s{2,}", " ", new.strip())
                        break
                else:
                    sys.exit(f"batch-l2: {h['file']}:{h['line']}: no `unverified = \"{b}\"`")
                path.write_text("\n".join(lines))
            if r["verdict"] in ("L2", "L3"):
                subprocess.run([sys.executable, "-I", str(ROOT / "tools/catalog/progress.py"), "set", r["address"],
                                r["verdict"], f"batch-l2 promotion of {b}: {r['evidence']}"], check=True, cwd=ROOT,
                               stdout=subprocess.DEVNULL)
            n += 1
    if ai_drop:
        keep = [l for l in ai_file.read_text().splitlines()
                if not (l.strip() and not l.startswith("#") and int(l.split()[0], 16) in ai_drop)]
        ai_file.write_text("\n".join(keep) + "\n")
    if gen2_add:
        gen2_file.write_text(gen2_file.read_text().rstrip("\n") + "\n" + "\n".join(gen2_add) + "\n")
    print(f"batch-l2: {n} hooks of {len(batches)} batches promoted ({len(ai_drop)} generated AI, {len(gen2_add)} gen2: "
          f"regenerate with tools/gen/ai_patterns.py / patterns.py, then queue.py)")


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    cmd, args = sys.argv[1], sys.argv[2:]
    if cmd == "plan" and args:
        return plan(args)
    if cmd == "plan-hooks" and args:
        return plan_hooks(args)
    if cmd == "promote-hooks":
        return promote_hooks(args)
    if cmd == "run":
        return run(args)
    if cmd == "report":
        return report(args)
    if cmd == "setkind" and len(args) == 2:
        setkind(args[0], {int(x, 16) for x in args[1].split(",")})
        return 0
    if cmd == "forget" and len(args) == 1:
        want = {int(x, 16) for x in args[0].split(",")}
        rows = [r for r in read_tsv(RESULTS) if int(r["addr"], 16) not in want]
        write_tsv(RESULTS, rows, RFIELDS)
        return 0
    if cmd == "reparse":
        plan_ = {r["address"].upper(): r for r in read_tsv(PLAN)}
        old = read_tsv(RESULTS)
        out, seen = [], set()
        for r in old:
            if r["tag"] in seen:
                continue
            seen.add(r["tag"])
            rows = [x for x in old if x["tag"] == r["tag"]]
            dirs = sorted(ROOT.glob(f"target/e2e/lane-*/port-l2-{r['tag']}"))
            hooks = [dict(plan_.get(x["addr"].upper(), {}), address=x["addr"], name=x["name"], batch=x["batch"])
                     for x in rows]
            if dirs:
                _, rows = parse_run(dirs[0], r["kind"], r["tag"], r["rec"], hooks)
            out += rows
        write_tsv(RESULTS, out, RFIELDS)
        print(f"batch-l2: {len(out)} result rows re-read")
        return 0
    if cmd == "promote" and args:
        return promote(args)
    if cmd == "record":
        return record(args)
    sys.exit(__doc__)


if __name__ == "__main__":
    sys.exit(main())
