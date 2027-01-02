#!/usr/bin/env python3
"""Tests when host.py measures, waits, pauses and stops. Made-up readings and a made-up clock; at the end one real busy process of its own."""
import json, os, subprocess, sys, time as real_time, types
H = os.path.dirname(os.path.abspath(__file__))
def host_with(*args):
    sys.argv = ["host.py", *args]; sys.modules.pop("host", None); sys.path.insert(0, H); import host; return host
bad = 0
def check(ok, what, more=""):
    global bad; bad += not ok; print(("ok      " if ok else "FAILED  ") + what + (f"  {more}" if not ok else ""), flush=True)

def world(host, story):
    """story(t) -> (idle, [(cores, pid, parent, name)], seconds since somebody touched it)"""
    w = types.SimpleNamespace(t=0.0, cpu={}, lines=[], status=[])
    def idle(): step(1.0); return story(w.t)[0]
    def step(s):
        for cores, pid, parent, name in story(w.t)[1]: w.cpu[pid] = (parent, w.cpu.get(pid, (0, 0, 0))[1] + cores * s, name)
        w.t += s
    host.idle = idle; host.untouched = lambda: story(w.t)[2]
    host.cpu_times = lambda: {1: (0, 0.0, "launchd"), os.getpid(): (1, 0.0, "python3"), **{p: w.cpu.get(p, (parent, 0.0, name)) for _, p, parent, name in story(w.t)[1]}}
    host.time = types.SimpleNamespace(time=lambda: 1e9 + w.t, sleep=step, strftime=real_time.strftime, gmtime=real_time.gmtime, perf_counter=real_time.perf_counter)
    host.show.line = lambda x="": w.lines.append(x); host.show.status = lambda x: w.status.append(x); host.show.error = lambda x: w.lines.append(x)
    return w
def outcome(f):
    try: return f()
    except SystemExit as e: return "stopped"
NAPTD = (.95, 700, 1, "prl_naptd")

h = host_with("macos"); w = world(h, lambda t: (95, [], 1e9)); q = h.quiet(); check(q["quiet"] and w.t <= 2, "quiet: measures at once")
w = world(h, lambda t: (90, [NAPTD], 1e9)); r = outcome(h.quiet); said = " ".join(w.lines)
check(r == "stopped" and 1700 < w.t < 1900, "a busy process that stays, although the computer is 90% idle: stops after half an hour, never measures", (r, w.t)); check("paused: prl_naptd (pid 700) isn't ours" in said and "restart the computer" in said, "it's named, and what to do", said)
w = world(h, lambda t: (82, [NAPTD] if t < 300 else [], 1e9) if t < 300 else (95, [], 1e9)); q = h.quiet(); check(q["quiet"] and 300 <= w.t < 305, "the process ends after 5 minutes: goes on at once", (q, w.t))
check(w.status and w.status[0].startswith("waiting: the processor is 18% busy; prl_naptd (pid 700) takes 0.9 cores") or "1.0 cores" in w.status[0], "the status names the processor's use and the process", w.status[:1]); check(not any("keyboard" in x for x in w.status), "and doesn't blame a user")
w = world(h, lambda t: (95, [], t)); q = h.quiet(); check(q["quiet"] and 30 < w.t < 34 and "waiting: keyboard or mouse were used" in w.status[0], "somebody typed: waits half a minute and says so", (q, w.t, w.status[:1]))
w = world(h, lambda t: (70, [(.3, i, 1, f"p{i}") for i in range(5, 12)], 1e9)); check(outcome(h.quiet) == "stopped", "many small ones together: not quiet either")
w = world(h, lambda t: (95, [(3, 800, os.getpid(), "node"), (2, 801, 1, "com.apple.Virtualization.VirtualMachine")], 1e9)); check(h.quiet()["quiet"], "what we started, and the VM that's measured, don't count")
w = world(h, lambda t: (92, [NAPTD], 1e9)); check("prl_naptd" in (h.undisturbed() or ""), "after a test: the process that's still there is found"); w = world(h, lambda t: (92, [NAPTD] if t < 10 else [], 1e9)); check(h.undisturbed() is None, "after a test: one that's gone after 10 s is none")
w = world(h, lambda t: (95, [] if t < 20 else [NAPTD], 1e9)); check(outcome(lambda: h.quiet(row=3, watch=45)) == "stopped", "after Windows: a process that starts spinning only after 20 s is found as well")
t_ = host_with("macos", "--trial"); w = world(t_, lambda t: (82, [NAPTD], 1e9)); q = t_.quiet(); check(not q["quiet"] and "prl_naptd" in q["not_quiet"] and w.t < 40, "a trial goes on after 30 s, and the test is marked", (q, w.t))

# --nobody-here
n_ = host_with("macos", "--nobody-here", "Caffeine fakes input every 120 s"); w = world(n_, lambda t: (95, [], 1)); q = n_.quiet(); check(q["quiet"] and w.t <= 2 and n_.in_use_since(0) is None, "--nobody-here: keyboard and mouse don't count", (q, w.t))
w = world(n_, lambda t: (90, [NAPTD], 1)); check(outcome(n_.quiet) == "stopped" and "prl_naptd" in " ".join(w.lines), "--nobody-here: a busy process counts as before"); w = world(n_, lambda t: (70, [], 1)); check(outcome(n_.quiet) == "stopped", "--nobody-here: so does a busy processor")
r = subprocess.run([sys.executable, "-B", f"{H}/host.py", "macos", "--nobody-here", " "], capture_output=True, text=True); check(r.returncode == 2 and "needs the reason" in r.stderr, "--nobody-here: not without a reason", r.stderr)

# The start check
FINE = {"available_gb": 30, "swap_gb": 0, "pressure": 1, "disk_gb": 200, "load": 1}
def start(**story):
    h = host_with("macos"); w = world(h, lambda t: (95, [], 1e9)); w.started = 0; h.os = types.SimpleNamespace(**{**vars(os), "makedirs": lambda *a, **k: None, "remove": lambda *a: None})
    def started(*a): w.started = w.t; return None, "log"
    h.guard = types.SimpleNamespace(reading=lambda: {**FINE, **{k: f(w.t) for k, f in story.items()}}, limits=lambda gb: real_guard.limits(gb, {"memory_gb": 32, "cores": 10}), unfit=real_guard.unfit, start=started)
    return outcome(lambda: h.fit(8, [])), w
import guard as real_guard
r, w = start(load=lambda t: 9.8 if t < 60 else 5); check(r is None and 60 <= w.started <= 65 and "the load is 9.8, more than 7.5" in w.status[0], "the load still has the last system in it: waits, says so, then starts", (r, w.started, w.status[:1]))
r, w = start(load=lambda t: 9.8); check(r == "stopped" and not w.started and 900 <= w.t < 910 and "for 15 minutes" in w.lines[-1], "the load stays: stops after 15 minutes", (r, w.t, w.lines))
r, w = start(load=lambda t: 9.8, available_gb=lambda t: 5); check(r == "stopped" and w.t == 0, "too little memory as well: stops at once", (r, w.t))

# Marked tests are rejected
import stats
good = {"quiet": True, "idle_before": 95, "in_use": False}; one = lambda x: {"macos": {"rounds": [{"round": 1, "tests": {"copy": x}}]}}
check(not stats.unsound(one(good)), "a sound test passes"); [check(stats.unsound(one({**good, **x})), f"rejected: {x}") for x in ({"quiet": False, "not_quiet": "busy"}, {"disturbed": "prl_naptd took 0.9 cores"}, {"in_use": True}, {"quiet": None})]
d_ = one({**good, "in_use": None}); check(stats.unsound(d_), "rejected: not checked, and nothing says why"); d_["macos"]["rounds"][0]["hands_not_checked"] = "Caffeine."; check(not stats.unsound(d_), "accepted: not checked, with the reason")
d_["macos"]["rounds"].insert(0, {"round": 1, "tests": {"copy": good}}); d_["macos"]["rounds"][1]["round"] = 2; t = stats.hands_said(d_); check("each test in macOS round 1. In macOS round 2 that check was switched off (Caffeine)" in t, "it's said which rounds were checked", t)
check(stats.unsound(one({"idle_before": 82, "in_use": False})), "rejected: a result from before this check existed")

# For real: a busy process that isn't the host's child, and root's processes can be read
spin = subprocess.Popen([sys.executable, "-c", "import time\nt = time.time()\nwhile time.time() - t < 30: pass"]); real_time.sleep(.5)
src = f"import sys; sys.path.insert(0, {H!r}); sys.argv = ['host.py', 'macos']; import host; c = host.cpu_times(); host.time.sleep(1); print(','.join(str(p) for n, p, _ in host.busiest(c, host.cpu_times(), 1) if n > .5), c[1][1] > 0)"
top, root = subprocess.run([sys.executable, "-B", "-c", src], capture_output=True, text=True).stdout.split(); spin.kill(); spin.wait()
check(str(spin.pid) in top.split(','), "real: a busy process is found"); check(root == "True", "real: the time of root's processes can be read")
print("\nall passed" if not bad else f"\n{bad} FAILED"); sys.exit(bool(bad))
