#!/usr/bin/env python3
"""Compares two result folders of osbench.py: report.py <macos folder> <winferos folder> <out folder>

Only (task, round) pairs that finished on both machines count. A task's value is the median of its rounds, so one
odd run doesn't decide (counts of calls that went wrong and passed runs: the mean); a total is the sum over tasks,
that is one pass through the whole benchmark. The 95% intervals come from resampling tasks and, inside each task,
rounds. "mean_change" is the same with means instead of medians."""
import csv
import gzip
import json
import random
import re
import statistics as st
import sys
from collections import Counter, defaultdict
from pathlib import Path

A, B, OUT = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
SIDES = ("macos", "winferos")
load = lambda p: {(r["task"], r["round"]): r for r in map(json.loads, (p / "runs.jsonl").read_text().splitlines())}
raw = dict(zip(SIDES, (load(A), load(B))))
pairs = sorted(set(raw["macos"]) & set(raw["winferos"]))
runs = {s: [raw[s][k] for k in pairs] for s in SIDES}
SUITES = ["coding", "understanding", "research", "discipline", "background", "repos"]

# Calls that count as a success although a part didn't run, with one yardstick for both shells: zsh drops a command whose
# pattern matches no file, bash hands the pattern on and the program complains; plus options and commands that aren't there.
PARTLY = re.compile(r"no matches found: .*|^(?:/\S*/)?(?:ls|cat|head|tail|wc|sed|grep|rg|find|cut|sort)(?: \([^)]*\))?: (?:cannot access )?'?[^'\n:]*[*?\[][^'\n:]*'?: No such file.*"
                    r"|^(?:/\S*/)?(?:ls|cat|head|tail|wc|sed|grep|rg|find|cut|sort|date|stat|xargs|awk|cp|mv|tar|mktemp|readlink|timeout): (?:illegal|invalid|unrecognized|unknown) option.*|command not found.*", re.M)
for s, folder in zip(SIDES, (A, B)):
    for r in runs[s]:
        out = {}
        with gzip.open(folder / "raw" / f"{r['task'].replace('/', '__')}.r{r['round']}.jsonl.gz", "rt", encoding="utf-8") as f:
            for line in f:
                e = json.loads(line)["e"]
                if e.get("type") == "user" and isinstance(e["message"].get("content"), list):
                    for b in e["message"]["content"]:
                        if isinstance(b, dict) and b.get("type") == "tool_result":
                            c = b.get("content")
                            out[len(out)] = c if isinstance(c, str) else "\n".join(x.get("text", "") for x in c or [])
        for c, text in zip(r["calls"], out.values()):
            h = PARTLY.search(text) if c["tool"] == "Bash" and not c["failed"] else None
            c["hidden"] = h.group(0)[:160] if h else None
METRICS = {
    "seconds": lambda r: r["seconds"],
    "model_s": lambda r: (r.get("api_ms") or 0) / 1000,
    "tool_s": lambda r: r["tool_s"],
    "other_s": lambda r: max(0.0, r["seconds"] - (r.get("api_ms") or 0) / 1000 - r["tool_s"]),
    "requests": lambda r: r["requests"],
    "calls": lambda r: len(r["calls"]),
    "calls_failed": lambda r: sum(c["failed"] for c in r["calls"]),
    "calls_hidden": lambda r: sum(bool(c["hidden"]) for c in r["calls"]),
    "calls_ok": lambda r: sum(not c["failed"] and not c["hidden"] for c in r["calls"]),
    "tool_output_chars": lambda r: sum(c["out_chars"] for c in r["calls"]),
    "tokens_all": lambda r: r.get("input", 0) + r.get("cache_write", 0) + r.get("cache_read", 0) + r.get("output", 0),
    "tokens_fresh": lambda r: r.get("input", 0) + r.get("cache_write", 0),
    "tokens_cached": lambda r: r.get("cache_read", 0),
    "tokens_out": lambda r: r.get("output", 0),
    "tokens_thinking": lambda r: r.get("thinking") or 0,
    "first_context": lambda r: r.get("first_context") or 0,
    "cost": lambda r: r.get("cost") or 0,
    "pass": lambda r: float(r["pass"]),
}


def by_task(metric, keep):
    f, d = METRICS[metric], {s: defaultdict(list) for s in SIDES}
    for s in SIDES:
        for r in runs[s]:
            if keep(r):
                d[s][r["task"]].append(f(r))
    return d


AS_MEAN = {"calls_failed", "calls_hidden", "pass"}


def compare(metric, keep=lambda r: True, n=4000, agg=None):
    agg = agg or (st.fmean if metric in AS_MEAN else st.median)
    d = by_task(metric, keep)
    names = sorted(d["macos"])
    if not names:
        return None
    mean = {s: {t: agg(d[s][t]) for t in names} for s in SIDES}
    tot = {s: sum(mean[s].values()) for s in SIDES}
    rnd = random.Random(7)
    ratios = []
    for _ in range(n):
        a = b = 0.0
        for t in rnd.choices(names, k=len(names)):
            x, y = d["macos"][t], d["winferos"][t]
            a += agg(rnd.choices(x, k=len(x)))
            b += agg(rnd.choices(y, k=len(y)))
        if a:
            ratios.append(b / a - 1)
    ratios.sort()
    return {"macos": tot["macos"], "winferos": tot["winferos"], "per_task": {s: tot[s] / len(names) for s in SIDES},
            "change": tot["winferos"] / tot["macos"] - 1 if tot["macos"] else None,
            "ci": [ratios[int(len(ratios) * .025)], ratios[int(len(ratios) * .975)]] if ratios else None,
            "better": sum(mean["winferos"][t] < mean["macos"][t] for t in names),
            "worse": sum(mean["winferos"][t] > mean["macos"][t] for t in names), "tasks": len(names)}


TUNED = {f"repos/{t}" for t in ("find", "bugfix", "feature", "rename", "review", "zfix", "zfeature", "zci")}
PROJECT = {"Hono": ("find", "bugfix", "feature", "rename", "review"), "Zustand": ("zfix", "zfeature", "zci"), "Click": ("pybug", "pyfeature"),
           "Cobra": ("gobug", "gofeature"), "Hexyl": ("rsbug", "rsfeature")}
GROUPS = {"without Hono and Zustand": lambda r: r["task"] not in TUNED, **{p: (lambda r, ts=ts: r["suite"] == "repos" and r["task"].split("/")[1] in ts) for p, ts in PROJECT.items()}}


def q(v, p):
    v = sorted(v)
    return v[min(len(v) - 1, int(p * len(v)))] if v else None


def latency(keep):
    out = {}
    for s in SIDES:
        v = [c["ms"] for r in runs[s] for c in r["calls"] if keep(c)]
        out[s] = {"n": len(v), "median": q(v, .5), "mean": st.fmean(v) if v else None, "p90": q(v, .9), "p99": q(v, .99)}
    return out


def why_failed(c):
    e = c["error"] or ""
    if c["tool"] != "Bash":
        return f"{c['tool']} refused"
    if "command not found" in e or "Exit code 127" in e:
        return "command not found"
    if "no matches found" in e or "parse error" in e or "(eval):" in e:
        return "shell refused the command"
    if "illegal option" in e or "invalid option" in e or "unrecognized option" in e:
        return "option not known"
    if "timed out" in e:
        return "timed out"
    return "command returned an error (such as a failing test)"


summary = {"pairs": len(pairs), "tasks": len({t for t, _ in pairs}), "rounds": dict(Counter(n for _, n in pairs)),
           "machines": {s: json.loads((p / "machine.json").read_text()) for s, p in zip(SIDES, (A, B))},
           "total": {m: compare(m) for m in METRICS},
           "suites": {s: {m: compare(m, lambda r, s=s: r["suite"] == s, 1500) for m in ("seconds", "model_s", "tool_s", "calls", "calls_failed", "calls_hidden", "requests", "tokens_all", "tokens_out", "cost", "pass")} for s in SUITES if any(r["suite"] == s for r in runs["macos"])},
           "mean_change": {m: (lambda c: c["change"])(compare(m, n=1, agg=st.fmean)) for m in ("seconds", "model_s", "tool_s", "calls", "tokens_all", "tokens_out", "cost")},
           "groups": {g: {m: compare(m, k, 1500) for m in ("seconds", "model_s", "tool_s", "calls", "tokens_all", "tokens_out", "cost", "pass")} for g, k in GROUPS.items()},
           "latency": {"all": latency(lambda c: True), **{t: latency(lambda c, t=t: c["tool"] == t) for t in sorted({c["tool"] for s in SIDES for r in runs[s] for c in r["calls"]})}},
           "failures": {s: dict(Counter(why_failed(c) for r in runs[s] for c in r["calls"] if c["failed"]).most_common()) for s in SIDES},
           "hidden": {s: dict(Counter((c["hidden"] or "")[:60] for r in runs[s] for c in r["calls"] if c["hidden"]).most_common(12)) for s in SIDES},
           "raw_counts": {s: {"calls": sum(len(r["calls"]) for r in runs[s]), "failed": sum(c["failed"] for r in runs[s] for c in r["calls"]),
                              "hidden": sum(bool(c["hidden"]) for r in runs[s] for c in r["calls"]), "passed": sum(r["pass"] for r in runs[s]),
                              "timed_out": sum(r["timed_out"] for r in runs[s]), "subagents": sum(r.get("subagents") or 0 for r in runs[s]),
                              "load_median": st.median(r["load"] for r in runs[s]), "load_max": max(r["load"] for r in runs[s])} for s in SIDES},
           "not_passed": {s: sorted(f"{r['task']} #{r['round']}" for r in runs[s] if not r["pass"]) for s in SIDES},
           "by_task": {}}
for t in sorted({t for t, _ in pairs}, key=lambda t: (SUITES.index(t.split("/")[0]), t)):
    row = {}
    for s in SIDES:
        rs = [r for r in runs[s] if r["task"] == t]
        sec = [r["seconds"] for r in rs]
        row[s] = {"n": len(rs), "passed": sum(r["pass"] for r in rs), "seconds": st.median(sec), "min": min(sec), "max": max(sec), "sd": st.stdev(sec) if len(sec) > 1 else 0,
                  **{m: (st.fmean if m in AS_MEAN else st.median)([METRICS[m](r) for r in rs]) for m in ("model_s", "tool_s", "calls", "calls_failed", "calls_hidden", "requests", "tokens_all", "tokens_fresh", "tokens_cached", "tokens_out", "cost")}}
    summary["by_task"][t] = row
OUT.mkdir(parents=True, exist_ok=True)
(OUT / "summary.json").write_text(json.dumps(summary, indent=1))
with open(OUT / "results.csv", "w", newline="") as f:
    w = csv.writer(f)
    cols = ["seconds", "model_s", "tool_s", "other_s", "requests", "calls", "calls_failed", "calls_hidden", "tokens_fresh", "tokens_cached", "tokens_out", "tokens_thinking", "first_context", "cost"]
    w.writerow(["machine", "task", "round", "passed", *cols])
    for s in SIDES:
        for r in runs[s]:
            w.writerow([s, r["task"], r["round"], int(r["pass"]), *[round(METRICS[m](r), 4) for m in cols]])
T = summary["total"]
print(f"{summary['pairs']} paired runs, {summary['tasks']} tasks, rounds {summary['rounds']}")
for m, c in T.items():
    print(f"{m:18} mac {c['macos']:12.1f}  os {c['winferos']:12.1f}  {c['change'] if c['change'] is None else format(c['change'], '+.1%')}  ci {[format(x, '+.1%') for x in c['ci'] or []]}  lower on {c['better']}/{c['tasks']}, higher on {c['worse']}")
for s, v in summary["suites"].items():
    print(s, {m: f"{c['macos']:.0f}->{c['winferos']:.0f}" for m, c in v.items() if c})
print("means instead:", {k: format(v, "+.1%") for k, v in summary["mean_change"].items()})
for g, v in summary["groups"].items():
    print(g, {m: f"{c['macos']:.0f}->{c['winferos']:.0f} ({c['change']:+.0%})" for m, c in v.items()}, [format(x, "+.0%") for x in v["seconds"]["ci"]])
for k in ("failures", "failures", "hidden", "raw_counts", "not_passed"):
    print(k, json.dumps(summary[k], default=str)[:1800])
