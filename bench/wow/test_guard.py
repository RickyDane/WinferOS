#!/usr/bin/env python3
"""Tests guard.py without a VM and without filling any memory: fake readings for each limit, and harmless processes it has to stop, or
must leave alone. Everything it starts is a `sleep` of its own."""
import json, os, shutil, signal, subprocess, sys, time
import guard

D = os.path.expanduser("~/Library/Caches/wow-guard-test"); shutil.rmtree(D, ignore_errors=True); os.makedirs(D + "/lima")
FINE = {"available_gb": 20, "swap_gb": 1, "pressure": 1, "disk_gb": 100, "load": 1}
bad = 0
def check(ok, what):
    global bad; bad += not ok; print(("ok      " if ok else "FAILED  ") + what, flush=True)
def alive(pid): return pid in guard.processes()[0]
def until(f, s=15):
    end = time.time() + s
    while time.time() < end:
        if f(): return True
        time.sleep(.1)
    return False

# A suite that hangs: it has a child, a grandchild, and one that has left its parent and its session. It ignores a friendly request to end.
SUITE = """import signal, subprocess, sys, time, json
if sys.argv[1] == 'deaf': signal.signal(signal.SIGTERM, signal.SIG_IGN)
a = subprocess.Popen(['/bin/sh', '-c', 'sleep 600 & echo $!; wait'], stdout=subprocess.PIPE, text=True)
b = subprocess.Popen([sys.executable, '-c', 'import subprocess; p = subprocess.Popen(["/bin/sleep", "600"], start_new_session=True); print(p.pid, flush=True); import time; time.sleep(float(%r))' % sys.argv[2]], stdout=subprocess.PIPE, text=True)
print(json.dumps([a.pid, int(a.stdout.readline()), int(b.stdout.readline())]), flush=True)
time.sleep(600)"""
def suite(how="nice", parent_lives="600"):
    p = subprocess.Popen([sys.executable, "-c", SUITE, how, parent_lives], stdout=subprocess.PIPE, text=True)
    return p, json.loads(p.stdout.readline())
def readings(**k):
    with open(f"{D}/fake.new", "w") as f: json.dump({**FINE, **k}, f)
    os.replace(f"{D}/fake.new", f"{D}/fake")
n = 0
def watch(p, *extra):
    global n; n += 1; log = f"{D}/{n}.log"
    g = subprocess.Popen([sys.executable, "-B", "guard.py", "watch", "--pid", str(p.pid), "--log", log, "--fake", f"{D}/fake", "--task", f"{D}/task", "--limactl", f"{D}/limactl", "--lima-home", f"{D}/lima", "--grace", "2", *extra])
    assert until(lambda: os.path.exists(log) and "available" in open(log).read()); return g, log

os.chdir(os.path.dirname(os.path.abspath(__file__)))
bystander = subprocess.Popen(["/bin/sleep", "600"], start_new_session=True)   # not the suite's: has to survive everything
# What stands in for limactl is passed as a setting. It only writes down what it was asked.
open(f"{D}/limactl", "w").write(f"#!/bin/sh\necho \"$@\" >> {D}/asked\n"); os.chmod(f"{D}/limactl", 0o755)

stop = guard.limits()["stop"]
cases = {"memory": dict(available_gb=stop["available_gb"] - .1), "swap": dict(swap_gb=1.1 + stop["swap_growth_gb"]), "disk": dict(disk_gb=stop["disk_gb"] - .1), "pressure": dict(pressure=4)}
for name, change in cases.items():
    readings(); p, kids = suite(); g, log = watch(p); time.sleep(2.5)
    steady = alive(p.pid) and all(map(alive, kids)) and g.poll() is None
    readings(**change); t = time.time(); ended = until(lambda: p.poll() is not None and not any(map(alive, kids))); took = time.time() - t
    g.wait(20); text = open(log).read()
    check(steady, f"{name}: nothing happens while all is fine"); check(ended, f"{name}: the suite and all it started are stopped, after {took:.1f} s"); check("STOP: " in text and g.returncode == 3, f"{name}: the log says why: " + next((l.split("STOP: ")[1] for l in text.splitlines() if "STOP" in l), "-"))
check(alive(bystander.pid), "a process that isn't the suite's is still there")

readings(); json.dump({"what": "a test", "until": time.time() + 4}, open(f"{D}/task", "w")); p, kids = suite("deaf"); g, log = watch(p); os.kill(p.pid, signal.SIGSTOP)
check(until(lambda: p.poll() is not None and not any(map(alive, kids)), 25), "time limit: a suite that hangs and doesn't listen is stopped"); g.wait(20); check("longer than it may" in open(log).read(), "time limit: the log says why"); os.remove(f"{D}/task")

readings(); many = guard.limits()["stop"]["processes"]
p = subprocess.Popen([sys.executable, "-c", f"import subprocess, time\nx = [subprocess.Popen(['/bin/sleep', '600']) for _ in range(15)]; time.sleep(4); x += [subprocess.Popen(['/bin/sleep', '600']) for _ in range({many})]; time.sleep(600)"]); time.sleep(1); g, log = watch(p); time.sleep(1)
seen = []; check(until(lambda: (seen.append(len([q for q in guard.processes()[0].values() if q.parent == p.pid])), p.poll() is not None)[1], 25) and max(seen) > many, f"too many processes: stopped ({max(seen)} sleeps at most)")
time.sleep(1); g.wait(20); check("processes, the limit is" in open(log).read(), "too many processes: the log says why"); check(not [q for q in guard.processes()[0].values() if q.name == "sleep" and q.started[0] > time.time() - 30 and q.pid != bystander.pid and q.parent == 1], "too many processes: none is left")

readings(); p, kids = suite(parent_lives="3"); g, log = watch(p); time.sleep(4); left = alive(kids[2]); p.kill(); p.wait()
check(left and until(lambda: not any(map(alive, kids))), "the suite crashes: what it left behind is stopped, also what had left its parent"); g.wait(20); check(g.returncode == 0, "the suite ends: the guard ends, too")

# A VM: its process is known by the number in the folder that has our name. One of somebody else's is beside it.
readings(); p, kids = suite(); vms = {}
def vm(name):
    os.makedirs(f"{D}/lima/{name}"); q = subprocess.Popen(["/bin/sleep", "600"], start_new_session=True); open(f"{D}/lima/{name}/vz.pid", "w").write(str(q.pid)); return q
g, log = watch(p, "--vm", "wow-test"); ours, theirs = vm("wow-test"), vm("somebody-elses"); time.sleep(2.5); readings(available_gb=1); g.wait(30)
check(ours.poll() is not None, "a VM: ours is stopped"); check(theirs.poll() is None, "a VM: somebody else's isn't"); check(open(f"{D}/asked").read() == "delete -f wow-test\n", "a VM: only ours is deleted")
# A number that now belongs to another process, which began later.
readings(); p2, _ = suite(); g, log = watch(p2, "--vm", "wow-old"); os.makedirs(f"{D}/lima/wow-old"); open(f"{D}/lima/wow-old/vz.pid", "w").write(str(bystander.pid)); os.utime(f"{D}/lima/wow-old/vz.pid", (time.time() - 3600,) * 2); readings(available_gb=1); g.wait(30)
check(alive(bystander.pid), "a VM: an old process number that belongs to something else now is left alone")
r = subprocess.run([sys.executable, "-B", "guard.py", "watch", "--pid", str(bystander.pid), "--vm", "winfer-os", "--log", f"{D}/x.log"], capture_output=True, text=True); check(r.returncode != 0 and "isn't one of the suite's" in r.stderr, "a VM without our name is refused")

for name, change in {"memory": dict(available_gb=5), "swap": dict(swap_gb=20), "disk": dict(disk_gb=10), "load": dict(load=99), "pressure": dict(pressure=2)}.items():
    readings(**change); r = subprocess.run([sys.executable, "-B", "guard.py", "run", "--memory", "8", "--fake", f"{D}/fake", "--", "/usr/bin/touch", f"{D}/started"], capture_output=True, text=True)
    check(r.returncode != 0 and "not started" in r.stderr and not os.path.exists(f"{D}/started"), f"start check, {name}: " + r.stderr.strip()[:110])
book = guard.limits(8, {"memory_gb": 32, "cores": 10}); check(not guard.unfit({"available_gb": 20, "swap_gb": 1, "pressure": 1, "disk_gb": 21, "load": 2}, book), "start check: a Mac with 32 GB, 21 GB of disk free and 20 GB available may run an 8 GB VM")
check(not guard.broken({"available_gb": 12, "swap_gb": 1, "pressure": 1, "disk_gb": 15}, {"swap_gb": 1}, 80, book), "and 12 GB available with the VM running is fine there")
readings(); r = subprocess.run([sys.executable, "-B", "guard.py", "run", "--memory", "8", "--fake", f"{D}/fake", "--log", f"{D}/r.log", "--", "/bin/sh", "-c", "sleep 1; exit 7"], capture_output=True, text=True); check(r.returncode == 7, "run: the command runs and its exit code comes back")
check(alive(bystander.pid), "after all that, the process that isn't the suite's is still there")
for q in (bystander, theirs, p, p2): q.kill() if q.poll() is None else None
print(f"\n{'all passed' if not bad else str(bad) + ' FAILED'}"); shutil.rmtree(D); sys.exit(bool(bad))
