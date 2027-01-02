#!/usr/bin/env python3
"""Fills the tables of BENCHMARKS.md from the measurements: page.py <summary.json> <commands macos> <commands winferos> <BENCHMARKS.md>
Replaces what stands between <!-- name --> and <!-- /name -->."""
import json
import re
import sys
from pathlib import Path

S, CM, CO = (json.loads(Path(p).read_text()) for p in sys.argv[1:4])
page = Path(sys.argv[4])
T, N = S["total"], S["tasks"]
pct = lambda x: "±0%" if round(100 * x) == 0 else f"{'+' if x > 0 else '−'}{abs(100 * x):.0f}%"
k = lambda x: f"{x / 1000:,.1f}k"
s1, d3, n0, n1 = (lambda x: f"{x:.1f} s"), (lambda x: f"${x:.3f}"), (lambda x: f"{x:,.0f}"), (lambda x: f"{x:.1f}")


def row(name, m, f, per_task=True):
    t = T[m]
    v = t["per_task"] if per_task else t
    return f"| {name} | {f(v['macos'])} | {f(v['winferos'])} | {pct(t['change'])} | {pct(t['ci'][0])} to {pct(t['ci'][1])} |"


raw = S["raw_counts"]
B = {}
B["result"] = "\n".join(["| Per task | macOS | WinferOS | Change | 95% interval |", "| --- | --- | --- | --- | --- |",
    row("**Total time**", "seconds", s1), row("Waiting for the model", "model_s", s1), row("Tools running", "tool_s", s1), row("Start-up and context", "other_s", s1),
    row("**Tool calls**", "calls", n1), row("Requests to the model", "requests", n1),
    row("**All tokens**", "tokens_all", k), row("Read from the cache", "tokens_cached", k), row("New input, with cache writes", "tokens_fresh", k), row("Output", "tokens_out", k), row("of it thinking", "tokens_thinking", k),
    row("Size of the first request", "first_context", k), row("Text returned by tools (characters)", "tool_output_chars", k), row("**Cost at list prices**", "cost", d3)])
c = lambda s, key: raw[s][key]
share = lambda s, key: f"{c(s, key)} ({100 * c(s, key) / c(s, 'calls'):.1f}%)"
fine = lambda s: c(s, "calls") - c(s, "failed") - c(s, "hidden")
L = S["latency"]["Bash"]
ms = lambda x: f"{x:,.0f} ms" if x < 1000 else f"{x / 1000:.1f} s"
B["calls"] = "\n".join([f"| All {S['pairs']} runs on each side | macOS | WinferOS |", "| --- | --- | --- |",
    f"| Tool calls | {c('macos', 'calls')} | {c('winferos', 'calls')} |",
    f"| Worked in full | {fine('macos')} ({100 * fine('macos') / c('macos', 'calls'):.1f}%) | {fine('winferos')} ({100 * fine('winferos') / c('winferos', 'calls'):.1f}%) |",
    f"| Returned an error | {share('macos', 'failed')} | {share('winferos', 'failed')} |",
    f"| Reported success, but a part didn't run | {share('macos', 'hidden')} | {share('winferos', 'hidden')} |",
    f"| Shell call, median | {ms(L['macos']['median'])} | {ms(L['winferos']['median'])} |",
    f"| Shell call, slowest tenth from | {ms(L['macos']['p90'])} | {ms(L['winferos']['p90'])} |"])
names = {"coding": "Coding: fixes, features, refactoring", "understanding": "Understanding code", "research": "Research in documents", "discipline": "Following instructions exactly",
         "background": "Background processes", "repos": "Real repositories"}
line = lambda name, g: (f"| {name} | {g['seconds']['tasks']} | {g['seconds']['per_task']['macos']:.1f} s | {g['seconds']['per_task']['winferos']:.1f} s | {pct(g['seconds']['change'])} | "
                        f"{pct(g['calls']['change'])} | {pct(g['tokens_all']['change'])} | {pct(g['cost']['change'])} |")
B["suites"] = "\n".join(["| Suite | Tasks | macOS | WinferOS | Time | Tool calls | Tokens | Cost |", "| --- | --- | --- | --- | --- | --- | --- | --- |", *[line(n, S["suites"][x]) for x, n in names.items()],
                         line("**All**", {m: T[m] for m in ("seconds", "calls", "tokens_all", "cost")})])
langs = {"Hono": "TypeScript", "Zustand": "TypeScript", "Click": "Python", "Cobra": "Go", "Hexyl": "Rust"}
B["repos"] = "\n".join(["| Repository | Tasks | macOS | WinferOS | Time | Tool calls | Tokens | Cost |", "| --- | --- | --- | --- | --- | --- | --- | --- |", *[line(f"{r} ({l})", S["groups"][r]) for r, l in langs.items()],
                        line("All 71 tasks but Hono's and Zustand's", S["groups"]["without Hono and Zustand"])])
W = {x["name"]: x for x in CO}


def cmd(a):
    b = W[a["name"]]
    assert a["exit"] == b["exit"] == 0, (a, b)
    r = a["median_ms"] / b["median_ms"]
    return f"| {a['name']} | {ms(a['median_ms']) if a['median_ms'] >= 10 else format(a['median_ms'], '.1f') + ' ms'} | {ms(b['median_ms']) if b['median_ms'] >= 10 else format(b['median_ms'], '.1f') + ' ms'} | {'about the same' if .87 < r < 1.15 else f'WinferOS {r:.1f}×' if r > 1 else f'macOS {1 / r:.1f}×'} |"


B["commands"] = "\n".join(["| Command | macOS | WinferOS | Faster |", "| --- | --- | --- | --- |", *map(cmd, CM)])
rows = []
for t, v in S["by_task"].items():
    a, b = v["macos"], v["winferos"]
    rows.append(f"| `{t}` | {a['seconds']:.1f} ({a['min']:.0f}–{a['max']:.0f}) | {b['seconds']:.1f} ({b['min']:.0f}–{b['max']:.0f}) | {pct(b['seconds'] / a['seconds'] - 1)} | {a['calls']:.0f} → {b['calls']:.0f} | "
                f"{a['tokens_all'] / 1000:.0f}k → {b['tokens_all'] / 1000:.0f}k | ${a['cost']:.3f} → ${b['cost']:.3f} | {a['passed']}/{a['n']} · {b['passed']}/{b['n']} |")
B["tasks"] = "\n".join(["| Task | macOS, s (range) | WinferOS, s (range) | Time | Tool calls | Tokens | Cost | Passed |", "| --- | --- | --- | --- | --- | --- | --- | --- |", *rows])
text = page.read_text(encoding="utf-8")
for name, body in B.items():
    text, n = re.subn(rf"(<!-- {name} -->\n).*?(<!-- /{name} -->)", lambda m: m[1] + body + "\n" + m[2], text, flags=re.S)
    assert n == 1, name
page.write_text(text, encoding="utf-8")
