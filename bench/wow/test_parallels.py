#!/usr/bin/env python3
"""Tests that Parallels' service is off whenever Windows isn't measured, and what happens to a round that's set aside. Parallels is a script here,
passed in as the settings --ps, --prlctl, --prlsrvctl and --osascript; nothing stands in for anything on PATH. Waits take no time."""
import json, os, shutil, subprocess, sys
H = os.path.dirname(os.path.abspath(__file__)); D = os.path.expanduser("~/Library/Caches/wow-parallels-test"); shutil.rmtree(D, ignore_errors=True); os.makedirs(D)
open(f"{D}/fake.py", "w").write('''import json, os, sys
D = %r; s = json.load(open(D + "/state")); who, args = sys.argv[1], sys.argv[2:]; on = lambda n: n in s["runs"]
def save(): json.dump(s, open(D + "/state", "w"))
if who != "ps": open(D + "/did", "a").write(who + " " + " ".join(args) + chr(10))
if who == "ps":
    if s.get("back"):   # something starts the service again, a few looks later
        s["back"] -= 1
        if not s["back"]: s["runs"].append("prl_disp_service")
        save()
    if s.get("ends"):   # ends by itself, some looks later
        s["ends"] -= 1
        if not s["ends"]: s["runs"] = []
        save()
    for i, n in enumerate(["launchd", *s["runs"]]): print(i + 1, *([1, "0:01.00"] if "-A" in args else []), "/Applications/Parallels Desktop.app/Contents/MacOS/" + n)
elif who == "prlctl" and s.get("closing"): s["closing"] -= 1; save(); print("Login failed: Unable to complete the operation. Parallels Desktop is shutting down. Try again later.", file=sys.stderr); sys.exit(1)
elif who == "prlctl":
    if not on("prl_disp_service"): open(D + "/did", "a").write("STARTED BY ASKING" + chr(10)); s["runs"].append("prl_disp_service"); save()
    print("UUID STATUS IP_ADDR NAME"); print("{1}", s.get("vm", "suspended"), "-", "Windows 11")
elif who == "prlsrvctl": s["runs"] = [n for n in s["runs"] if n == s.get("stuck") or n not in ("prl_disp_service", "prl_naptd")]; s["back"] = s.get("returns", 0); save()
elif who == "osascript" and not s.get("stays"): s["runs"] = [n for n in s["runs"] if n != "prl_client_app"]; save()
''' % D)
bad = 0
def check(ok, what, more=""):
    global bad; bad += not ok; print(("ok      " if ok else "FAILED  ") + what + (f"\n{more}" if not ok else ""), flush=True)
def host(state, code, *args):
    json.dump(state, open(f"{D}/state", "w")); open(f"{D}/did", "w").close(); fake = f"{sys.executable} '{D}/fake.py' "
    settings = [x for n in ("ps", "prlctl", "prlsrvctl", "osascript") for x in ("--" + n, fake + n)]
    src = f"""import sys; sys.path.insert(0, {H!r}); sys.argv = ['host.py', *{[*args, *settings]!r}]
import host, time
clock = [0.0]; now = time.time; time.sleep = lambda s: clock.__setitem__(0, clock[0] + s); time.time = lambda: now() + clock[0]
host.OUT = {D + '/out'!r}; host.o.limactl = None
{code}"""
    r = subprocess.run([sys.executable, "-B", "-c", src], capture_output=True, text=True, timeout=60); return r.returncode, r.stdout + r.stderr, open(f"{D}/did").read(), json.load(open(f"{D}/state"))["runs"]
OFF, SERVICE = "host.main()", ["prl_disp_service", "prl_naptd"]

c, out, did, left = host({"runs": SERVICE}, OFF, "parallels-off"); check(c == 0 and "service is off" in out and "prlsrvctl shutdown\n" in did and not left, "Windows is suspended: the service is turned off, without force", (c, out, did))
c, out, did, left = host({"runs": SERVICE + ["prl_vm_app"], "vm": "running"}, OFF, "parallels-off"); check(c == 1 and "a Parallels VM is running" in out and "prlsrvctl" not in did, "a Parallels VM runs: never", (c, out, did))
c, out, did, left = host({"runs": SERVICE, "vm": "resuming"}, OFF, "parallels-off"); check(c == 1 and "Windows 11 is resuming" in out and "prlsrvctl" not in did, "a VM is just resuming: never", (c, out, did))
c, out, did, left = host({"runs": SERVICE, "stuck": "prl_naptd"}, OFF, "parallels-off"); check(c == 1 and "prl_naptd (pid 2) still runs" in out and "sudo kill -9 2" in out, "prl_naptd is stuck: stops, names it, and says what helps", (c, out, did))
c, out, did, left = host({"runs": SERVICE, "returns": 6}, OFF, "parallels-off"); check(c == 1 and "prl_disp_service" in out and "still runs" in out, "the service comes back after some seconds: noticed", (c, out, did))
c, out, did, left = host({"runs": SERVICE + ["prl_client_app"]}, OFF, "parallels-off"); check(c == 0 and did.index("osascript") < did.index("prlsrvctl"), "its window is open without a VM: asked to quit first", (c, out, did))
c, out, did, left = host({"runs": SERVICE + ["prl_client_app"], "stays": 1}, OFF, "parallels-off"); check(c == 1 and "doesn't quit when asked" in out and "prlsrvctl" not in did, "the window stays: stops, no force", (c, out, did))
c, out, did, left = host({"runs": []}, "host.parallels_off(); print(host.named_vms(), host.parallels_vms(), host.vms()); host.alone()", "macos", "--trial"); check(c == 0 and "[] [] []" in out and not did, "the service is off: nobody asks Parallels, which would start it", (c, out, did))
c, out, did, left = host({"runs": ["prl_vm_app"]}, "print(host.vms())", "macos"); check("a Parallels VM" in out and not did, "a running VM is seen by its process", (c, out, did))
c, out, did, left = host({"runs": []}, "host.parallels_usable()", "all"); check("Parallels answers as usual" in out and left == ["prl_disp_service"], "at the very end Parallels is there again", (c, out, did))
for system, how in (("macos", "native_round('macos')"), ("winferos", "vm_round('winferos')"), ("debian", "vm_round('debian')")):
    c, out, did, left = host({"runs": SERVICE}, f"host.alone = lambda *a, **k: print('looks for VMs, service on:', bool(host.parallels_service())) or sys.exit(0)\nhost.{how}", system); check("service on: False" in out and "prlsrvctl shutdown" in did, f"before {system}: the service is off before anything else", (c, out, did))
for up, want in ((20, "started"), (90000, "restarted")):
    code = f"""host.alone = lambda *a, **k: 0; host.fit = lambda *a: None; host.windows_on = lambda: time.sleep(40)
import subprocess; host.ssh = lambda s, **k: subprocess.CompletedProcess(s, 0, '{up}', ''); did = []; host.windows_restart = lambda: did.append(1); host.settle = lambda: print('restarted' if did else 'started') or sys.exit(0); host.windows_round()"""
    c, out, did, left = host({"runs": []}, code, "windows"); check(out.strip().endswith(want) and not did, f"Windows has been up for {up} s after opening it: {want}", (c, out, did))

c, out, did, left = host({"runs": SERVICE, "ends": 12}, OFF, "parallels-off"); check(c == 0 and "ended by itself" in out and not did, "after quitting, the service ends by itself: waits, calls nothing", (c, out, did))
c, out, did, left = host({"runs": SERVICE + ["prl_vm_app"], "vm": "running", "closing": 3}, "print(host.named_vms())", "macos"); check("['parallels: Windows 11']" in out and did.count("prlctl") == 4, "'shutting down, try again later' is asked again", (c, out, did))
c, out, did, left = host({"runs": SERVICE + ["prl_vm_app"], "closing": 999}, "print(host.named_vms(), host.parallels_vms())", "macos"); check("['parallels: a VM'] None" in out, "it never answers: the running VM counts all the same, and it isn't taken for 'no VM'", (c, out, did))

# A round that's set aside
os.makedirs(f"{D}/out"); P = f"{D}/out/winferos.partial.json"; plan = ["macos", "winferos", "debian", "windows", "windows", "debian", "winferos", "macos"]
one = {"started": "2027-01-01T18:45:00Z", "tests": {"vm_ready": {"complete": True, "variants": {"limactl": {"command": "x", "samples": [{"s": 20.1}, {"s": 160.0}]}}}}}
json.dump({"saved": 1, "work": [], "round": one}, open(P, "w")); json.dump({"plan": plan, "options": [4, 8, False, None], "done": 1}, open(f"{D}/out/plan.state", "w")); open(f"{D}/out/macos.json", "w").write("{}")
c, out, did, left = host({"runs": []}, OFF, "set-aside", "--system", "winferos"); check(c == 1 and os.path.exists(P), "set aside without a reason: refused", out)
c, out, did, left = host({"runs": []}, OFF, "set-aside", "--system", "winferos", "--why", "prl_naptd was busy"); kept = os.listdir(f"{D}/out/set-aside")
check(c == 0 and not os.path.exists(P) and len(kept) == 1 and json.load(open(f"{D}/out/set-aside/{kept[0]}"))["round"] == one, "set aside: every sample is kept, with the reason", out)
c, out, did, left = host({"runs": []}, "ran = []; host.one = lambda s: ran.append(s); host.windows_end = lambda more=True: None; host.clean = host.show.compare = lambda *a: None\nhost.main(); print(ran)", "all", "--nobody-here", "why"); check(str(plan[1:]) in out, "and the plan goes on with WinferOS's round, also with --nobody-here, without measuring macOS again", out)
c, out, did, left = host({"runs": []}, "r, steps = host.run_steps('/bin/sh', '-c', 'echo \"==> One\" >&2; echo no step >&2; echo \"==> Two\" >&2; echo result; exit 3', timeout=10); print(r.returncode, r.stdout.strip(), [x for _, x in steps])", "winferos"); check("3 result ['One', 'Two']" in out, "the installer's steps are timed, its answer stays the same", out)
shutil.rmtree(D); print("\nall passed" if not bad else f"\n{bad} FAILED"); sys.exit(bool(bad))
