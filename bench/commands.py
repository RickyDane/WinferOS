#!/usr/bin/env python3
"""Times fixed commands, without a model: commands.py <work folder> <out.json>. Each one runs in the shell Claude Code uses on
this system (zsh on macOS, bash on WinferOS), 3 times for warmth and then 15 times (5 for those over 2 s); the median counts."""
import json, os, statistics, subprocess, sys, time
W, OUT = os.path.abspath(sys.argv[1]), sys.argv[2]
SH = ["/bin/zsh", "-f", "-c"] if sys.platform == "darwin" else ["/bin/bash", "-c"]
H, Z, C, G, X = (f"{W}/{r}" for r in ("hono", "zustand", "click", "cobra", "hexyl"))
CMDS = [("start a shell", H, "true", ""), ("git status", H, "git status --short", ""), ("git grep", H, "git grep -n resolveCallback", ""),
        ("git log -20", H, "git log -20 --stat", ""), ("rg in the sources", H, "rg -n 'export const' src", ""),
        ("grep -rn in node_modules", Z, "grep -rn 'useSyncExternalStore' node_modules/.pnpm | tail -1", ""),
        ("find by name", H, "find . -name '*.test.ts' | wc -l", ""), ("sed -n of a file", H, "sed -n 100,160p src/context.ts", ""),
        ("read five files with cat", H, "cat src/hono.ts src/context.ts src/request.ts src/router.ts src/types.ts | wc -c", ""),
        ("start python3", H, "python3 -c pass", ""), ("start node", H, "node -e 0", ""),
        ("Zustand: type check (tsc)", Z, "pnpm exec tsc --noEmit", ""), ("Zustand: unit tests (vitest)", Z, "pnpm exec vitest run", ""),
        ("Zustand: lint (eslint)", Z, "pnpm exec eslint .", ""),
        ("Hono: one test file (vitest)", H, "pnpm exec vp test --run --project main src/utils/cookie.test.ts", ""),
        ("Cobra: go vet, tests from scratch", G, "go vet ./... && go test -count=1 ./...", ""), ("Cobra: go build from scratch", G, "go build -a ./...", ""),
        ("Hexyl: cargo build after an edit", X, "cargo build -q", "touch src/main.rs"), ("Hexyl: cargo build from scratch", X, "cargo build -q", "cargo clean -q"),
        ("copy 2,000 small files", H, "rm -rf ../t/cp && cp -R src ../t/cp && rm -rf ../t/cp", "")]
res = []
for name, cwd, cmd, before in CMDS:
    def go():
        if before: subprocess.run([*SH, before], cwd=cwd, capture_output=True)
        t = time.perf_counter(); r = subprocess.run([*SH, cmd], cwd=cwd, capture_output=True, stdin=subprocess.DEVNULL); return (time.perf_counter() - t) * 1000, r.returncode
    warm = [go() for _ in range(1 if "scratch" in name else 3)]
    v = [go() for _ in range(5 if warm[-1][0] > 2000 else 15)]
    res.append({"name": name, "median_ms": round(statistics.median(x[0] for x in v), 2), "min_ms": round(min(x[0] for x in v), 2), "max_ms": round(max(x[0] for x in v), 2), "n": len(v), "exit": v[-1][1]})
    print(res[-1], flush=True)
json.dump(res, open(OUT, "w"), indent=1)
