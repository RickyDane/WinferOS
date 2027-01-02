#!/usr/bin/env python3
"""Draws the charts of BENCHMARKS.md from report.py's summary: charts.py <summary.json> <folder for the SVGs>"""
import json
import sys
from pathlib import Path

S, OUT = json.loads(Path(sys.argv[1]).read_text()), Path(sys.argv[2])
OUT.mkdir(parents=True, exist_ok=True)
MODES = {"light": dict(bg="#ffffff", ink="#191919", soft="#666666", grid="#e4e4e4", os="#257de0", mac="#f47230"),
         "dark": dict(bg="#0d1117", ink="#efefef", soft="#9c9c9c", grid="#30363d", os="#338ced", mac="#e76624")}
FONT = "system-ui,-apple-system,'Segoe UI',Helvetica,Arial,sans-serif"
W = 800


class Svg:
    def __init__(self, h, c, title):
        self.h, self.c, self.title, self.x = h, c, title, []

    def text(self, x, y, s, size=13, color="ink", anchor="start", weight=400):
        s = str(s).replace("&", "&amp;").replace("<", "&lt;")
        self.x.append(f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size}" fill="{self.c[color]}" text-anchor="{anchor}" font-weight="{weight}">{s}</text>')

    def line(self, x1, y1, x2, y2, color="grid", w=1, dash=""):
        self.x.append(f'<line x1="{x1:.1f}" y1="{y1:.1f}" x2="{x2:.1f}" y2="{y2:.1f}" stroke="{self.c[color]}" stroke-width="{w}"{f" stroke-dasharray={chr(34)}{dash}{chr(34)}" if dash else ""}/>')

    def bar(self, x, y, w, h, color):  # grows to the right, round at its end
        r = min(4, w)
        self.x.append(f'<path d="M{x:.1f} {y:.1f}h{w - r:.1f}q{r} 0 {r} {r}v{h - 2 * r:.1f}q0 {r} -{r} {r}h-{w - r:.1f}z" fill="{self.c[color]}"/>')

    def column(self, x, y0, w, dy, color):  # dy < 0: up, > 0: down
        r, s = min(2, abs(dy)), 1 if dy > 0 else -1
        self.x.append(f'<path d="M{x:.1f} {y0:.1f}v{dy - s * r:.1f}q0 {s * r} {r} {s * r}h{w - 2 * r:.1f}q{r} 0 {r} {-s * r}v{-(dy - s * r):.1f}z" fill="{self.c[color]}"/>')

    def key(self, x, y, items):
        for color, name in items:
            self.x.append(f'<rect x="{x}" y="{y - 10}" width="12" height="12" rx="3" fill="{self.c[color]}"/>')
            self.text(x + 18, y, name, 13, "soft")
            x += 34 + 7.2 * len(name)

    def save(self, name, mode):
        (OUT / f"{name}-{mode}.svg").write_text(
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {self.h}" width="{W}" height="{self.h}" role="img" aria-label="{self.title}" font-family="{FONT}">'
            f'<title>{self.title}</title><rect width="{W}" height="{self.h}" fill="{self.c["bg"]}"/>{"".join(self.x)}</svg>\n', encoding="utf-8")


T = S["total"]
for mode, c in MODES.items():
    # 1. WinferOS against macOS, macOS = 100
    rows = [("Tool calls", "calls"), ("Model requests", "requests"), ("Time waiting for the model", "model_s"), ("Output tokens", "tokens_out"),
            ("All tokens", "tokens_all"), ("Total time", "seconds"), ("Cost at list prices", "cost"),
            ("First request’s size", "first_context"), ("Start-up and context", "other_s")]
    v = Svg(92 + 34 * len(rows) + 34, c, "WinferOS against macOS for one pass through 71 tasks, macOS = 100, lower is better")
    v.text(16, 28, "WinferOS against macOS, macOS = 100", 17, weight=600)
    v.text(16, 49, f"One pass through {S['tasks']} tasks with Claude Sonnet 5.6, high effort. Lower is better.", 13, "soft")
    x0, top, span = 220, 78, 540
    px = lambda p: x0 + span * p / 160
    bottom = top + 34 * len(rows)
    for p in (0, 50, 150):
        v.line(px(p), top, px(p), bottom)
        v.text(px(p), bottom + 20, p, 12, "soft", "middle")
    for i, (name, m) in enumerate(rows):
        y, p = top + 34 * i + 8, 100 * T[m]["winferos"] / T[m]["macos"]
        v.text(x0 - 12, y + 14, name, 13, "ink", "end")
        v.bar(px(0), y, px(p) - px(0), 18, "os")
        v.text(px(p) + (8 if abs(p - 100) > 12 or p > 100 else 8), y + 14, f"{p:.0f}", 13, "ink", weight=600)
    v.line(px(100), top, px(100), bottom, "soft", 1.5, "6 4")
    v.text(px(100), bottom + 20, "macOS 100", 12, "soft", "middle")
    v.save("overview", mode)

    # 2. Seconds per task, by suite
    names = {"coding": "Coding", "understanding": "Understanding code", "research": "Research in documents", "discipline": "Following instructions",
             "background": "Background processes", "repos": "Real repositories"}
    v = Svg(92 + 56 * len(names) + 34, c, "Average seconds per task by suite, macOS and WinferOS")
    v.text(16, 28, "Seconds per task", 17, weight=600)
    v.text(16, 49, "Average over the tasks of each suite, each task the median of three runs. Lower is better.", 13, "soft")
    v.key(16, 73, [("os", "WinferOS"), ("mac", "macOS")])
    top, x0, span = 86, 220, 520
    per = {k: {s: S["suites"][k]["seconds"]["per_task"][s] for s in ("macos", "winferos")} for k in names}
    px = lambda p: x0 + span * p / 40
    bottom = top + 56 * len(names)
    for p in (0, 10, 20, 30, 40):
        v.line(px(p), top, px(p), bottom)
        v.text(px(p), bottom + 20, p, 12, "soft", "middle")
    for i, (k, name) in enumerate(names.items()):
        y = top + 56 * i + 10
        v.text(x0 - 12, y + 15, name, 13, "ink", "end")
        v.text(x0 - 12, y + 31, f"{S['suites'][k]['seconds']['tasks']} tasks", 12, "soft", "end")
        for j, (s, col) in enumerate((("winferos", "os"), ("macos", "mac"))):
            v.bar(px(0), y + 19 * j, px(per[k][s]) - px(0), 17, col)
            v.text(px(per[k][s]) + 7, y + 19 * j + 13, f"{per[k][s]:.1f}", 12.5, "ink")
    v.save("suites", mode)

    # 3. Every task's change in time
    ch = sorted(100 * (t["winferos"]["seconds"] / t["macos"]["seconds"] - 1) for t in S["by_task"].values())
    faster, slower = sum(x < 0 for x in ch), sum(x > 0 for x in ch)
    v = Svg(330, c, f"Change in time for each of the {len(ch)} tasks: {faster} faster on WinferOS, {slower} slower")
    v.text(16, 28, f"{faster} of {len(ch)} tasks took less time on WinferOS", 17, weight=600)
    v.text(16, 49, "Change in total time against macOS, one column per task, median of three runs each.", 13, "soft")
    v.key(16, 73, [("os", "less time"), ("mac", "more time")])
    x0, top, span, hi, lo = 62, 92, 720, 20, -80
    py = lambda p: top + 216 * (hi - p) / (hi - lo)
    for p in (20, 0, -20, -40, -60, -80):
        v.line(x0, py(p), x0 + span, py(p), "soft" if p == 0 else "grid")
        v.text(x0 - 8, py(p) + 4, f"{'+' if p > 0 else '−' if p < 0 else ''}{abs(p)}%", 12, "soft", "end")
    step = span / len(ch)
    for i, x in enumerate(ch):
        v.column(x0 + step * i + 1, py(0), step - 2, py(x) - py(0), "os" if x < 0 else "mac")
    v.save("tasks", mode)
print("drawn", *sorted(p.name for p in OUT.glob("*.svg")))
