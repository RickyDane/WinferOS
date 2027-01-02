#!/usr/bin/env python3
"""Tests how Windows makes room for the next system and gets fresh again, and the order of the rounds. Parallels and Windows are made up."""
import io, json, os, subprocess, sys, tempfile, types
H = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, H); sys.dont_write_bytecode = True
bad = 0
def check(ok, what, more=""):
    global bad; bad += not ok; print(("ok      " if ok else "FAILED  ") + what + (f"  {more}" if not ok else ""), flush=True)

def world(*args, vms=("running",), quits="suspended", boots=True):
    sys.argv = ["host.py", *args]; sys.modules.pop("host", None); import host
    w = types.SimpleNamespace(t=0.0, states=list(vms), did=[], said=[], boot="2027-01-01T10:00:00", back=None, quits=quits)
    def run(*a, **k):
        if a[0].endswith("prlctl"): return subprocess.CompletedProcess(a, 0, "UUID  STATUS  IP_ADDR  NAME\n" + "".join(f"{{{i}}}  {s}  -  Windows {i}\n" for i, s in enumerate(w.states)), "")
        if a[0].endswith("osascript"):
            w.did.append("quit Parallels")
            if w.quits: w.states = [w.quits if s == "running" else s for s in w.states]
            return subprocess.CompletedProcess(a, 0, "", "" if w.quits else "User canceled. (-128)")
        raise AssertionError(a)
    def ssh(script, **k):
        out, code = "", 0
        if "LastBootUpTime" in script:
            if w.back and w.t >= w.back: w.boot, w.back = "2027-01-01T11:00:00", None
            out, code = ("", 255) if w.back and w.t > w.back - 30 else (w.boot, 0)
        elif "/r" in script: w.did.append("restart"); w.back = w.t + 40 if boots else None
        elif "/s" in script: w.did.append("shutdown"); w.states = ["stopped"]
        return subprocess.CompletedProcess(script, code, out, "")
    def sleep(s): w.t += s
    host.run, host.ssh, host.o.limactl, host.o.prlctl = run, ssh, None, "prlctl"; host.parallels_service = lambda: [(1, "prl_disp_service")]; host.parallels_off = lambda: w.did.append("turns the service off")
    host.vms = lambda: ["a Parallels VM"] * w.states.count("running"); host.windows_clear = lambda *a, **k: w.did.append("looks for open programs") or []
    host.quiet = lambda **k: w.did.append("looks for quiet"); host.time = types.SimpleNamespace(time=lambda: 1e9 + w.t, sleep=sleep)
    host.show = types.SimpleNamespace(**{n: (lambda *a, **k: w.said.append(a[0] if a else "")) for n in ("line", "status", "error", "plan", "compare", "title")})
    return host, w
def outcome(f):
    try: f(); return "fine"
    except SystemExit: return "stopped"

h, w = world("all"); r = outcome(h.windows_end); check(r == "fine" and w.did == ["quit Parallels", "turns the service off", "looks for quiet"] and w.states == ["suspended"], "suspend is the usual way: quits Parallels, turns its service off, then looks for quiet", (r, w.did))
check(h.named_vms() == [], "a suspended VM doesn't count as running")
h, w = world("all", quits=None); check(outcome(h.windows_end) == "stopped" and "Parallels may be asking" in w.said[-1] and w.t <= 302, "Parallels doesn't quit: stops after 5 minutes and says so", w.said)
h, w = world("all", vms=("running", "running")); check(outcome(h.windows_end) == "stopped" and not w.did, "two Parallels VMs are running: touches neither", w.did)
h, w = world("all", vms=("running", "suspended")); check(outcome(h.windows_end) == "fine", "another one that's suspended doesn't matter")
h, w = world("all", "--windows-end", "shutdown"); check(outcome(h.windows_end) == "fine" and w.did == ["looks for open programs", "shutdown", "turns the service off", "looks for quiet"], "shutdown, if that's wanted", w.did)
h, w = world("all"); outcome(lambda: h.windows_end(more=False)); check(w.did == ["quit Parallels"], "nothing follows: no need to look for quiet", w.did)
h, w = world("all"); r = outcome(h.windows_restart); check(r == "fine" and w.did == ["looks for open programs", "restart", "looks for quiet"] and w.boot.endswith("11:00:00"), "restart: waits until Windows is really back, then looks for quiet", (r, w.did, w.boot))
h, w = world("all", boots=False); check(outcome(h.windows_restart) == "stopped" and w.t < 920 and "didn't come back within 15 minutes" in w.said[-1], "Windows doesn't restart: stops after 15 minutes and says so", (w.t, w.said[-1:]))

# The order
def order(*args, vms=("stopped",)):
    with tempfile.TemporaryDirectory() as d:
        h, w = world("all", "--trial", *args, vms=vms); h.OUT = h.WORK = d; h.clean = h.parallels_usable = lambda: None; ran = []
        h.os.makedirs(d, exist_ok=True); h.one = lambda s: (ran.append(s), w.states.__setitem__(0, "running") if s == "windows" else None); h.windows_end = lambda more=True: (ran.append("end" + ("" if more else " (last)")), w.states.__setitem__(0, "suspended"))
        h.main(); return ran
A, B, C, W = "macos", "winferos", "debian", "windows"
check(order() == [A, B, C, W, W, "end", C, B, A], "the usual order", order()); check(order("--windows-last") == [A, B, C, C, B, A, W, W, "end (last)"], "Windows last: all its rounds in one block", order("--windows-last"))
check(order(vms=("running",))[0] == "end", "Windows runs at the start: it makes room first"); check(W not in order("--no-windows", "--windows-last"), "without Windows")

# What's said about it
import stats
d = lambda **k: {s: {"rounds": [{"started": f"2027-01-01T{t}"} for t in ts]} for s, ts in k.items()}
check(stats.windows_last(d(macos=["10", "15"], windows=["16", "17"])), "seen from the results: Windows was last"); check(not stats.windows_last(d(macos=["10", "15"], windows=["12", "13"])) and not stats.windows_last(d(macos=["10"])), "and when it wasn't")
print("\nall passed" if not bad else f"\n{bad} FAILED"); sys.exit(bool(bad))
