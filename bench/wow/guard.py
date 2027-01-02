#!/usr/bin/env python3
"""Keeps the benchmark from taking the computer down. A small process of its own, which goes on when the suite hangs.

  guard.py watch --pid <suite> --vm wow-...   what host.py starts: watches that process and everything it starts
  guard.py run --vm wow-... --memory 6 -- <command>   checks whether the computer is fit, then runs a command under watch
  guard.py limits [--memory 8]                what it allows on this computer, and how the computer is doing

It reads memory, swap, disk and processes straight from the kernel, as starting a program for it could hang with everything else. Every
2 seconds it writes a line to ~/Library/Logs/wow-bench/, synced to the disk, so that a crash doesn't take it along. If a limit is passed it
stops what the suite started, and nothing else: processes it has seen begin under the suite, by number and start time, and the VMs it was
given by their wow-... names. Never by a pattern. macOS only."""
import argparse, collections, ctypes, json, os, re, signal, struct, subprocess, sys, time

EVERY = 2.0
LOGS = os.path.expanduser("~/Library/Logs/wow-bench")
GB = 1e9
libc = ctypes.CDLL(None, use_errno=True)


# --- Readings ---

def sysctl(name, size=8):
    buf, n = ctypes.create_string_buffer(size), ctypes.c_size_t(size)
    if libc.sysctlbyname(name.encode(), buf, ctypes.byref(n), None, ctypes.c_size_t(0)): return None
    return int.from_bytes(buf.raw[:n.value], "little") if size <= 8 else buf.raw


Proc = collections.namedtuple("Proc", "pid parent group started name")
def processes():
    """All of this user's: {pid: Proc}. Others can't be read, and aren't ours."""
    pids = (ctypes.c_uint32 * 32768)()
    n = libc.proc_listallpids(pids, ctypes.sizeof(pids)); found = {}
    buf = ctypes.create_string_buffer(136)
    for pid in pids[:max(0, n)]:
        if libc.proc_pidinfo(pid, 3, ctypes.c_uint64(0), buf, 136) != 136: continue
        u = struct.unpack_from("12I16s32s5Ii2Q", buf.raw)
        name = (u[13].split(b"\0")[0] or u[12].split(b"\0")[0]).decode("utf-8", "replace")
        if u[1] != 5: found[pid] = Proc(pid, u[4], u[15], (u[-2], u[-1]), name)   # 5: ended, waiting to be collected
    return found, n


def footprint(pid):
    buf = ctypes.create_string_buffer(256)
    return struct.unpack_from("Q", buf.raw, 72)[0] if libc.proc_pid_rusage(pid, 0, buf) == 0 else 0


def computer():
    """The size of this one, which the limits depend on."""
    return {"memory_gb": sysctl("hw.memsize") / 2**30, "cores": sysctl("hw.logicalcpu", 4)}


def reading(fake=None):
    """How the computer is doing. fake: a JSON file with values that replace the real ones, for the tests."""
    page = sysctl("vm.pagesize", 4)
    pages = sum(sysctl("vm." + k, 4) or 0 for k in ("page_free_count", "page_pageable_external_count", "page_purgeable_count"))
    disk = os.statvfs(os.path.expanduser("~"))
    r = {"available_gb": pages * page / 2**30, "swap_gb": struct.unpack_from("3Q", sysctl("vm.swapusage", 32))[2] / 2**30, "pressure": sysctl("kern.memorystatus_vm_pressure_level", 4) or 1,
         "disk_gb": disk.f_bavail * disk.f_frsize / GB, "load": os.getloadavg()[0]}
    if fake:
        try: r.update(json.load(open(fake)))
        except (OSError, ValueError): pass
    return r


def limits(vm_gb=0, c=None, disk_need=6):
    """For this computer. For a VM of 8 GB: on a Mac with 32 GB it starts from 12 GB available, and stops below 3.2."""
    c = c or computer(); m = c["memory_gb"]
    stop_disk = max(5, m / 4)   # room for macOS's swap files
    return {"start": {"available_gb": vm_gb + m / 8, "swap_gb": m / 8, "disk_gb": stop_disk + disk_need, "load": c["cores"] * .75},
            "stop": {"available_gb": m / 10, "swap_growth_gb": m / 16, "disk_gb": stop_disk, "processes": 150 + 10 * c["cores"], "pressure": 4}}


def unfit(r, limit):
    """Why nothing should start now."""
    s, why = limit["start"], []
    if r["available_gb"] < s["available_gb"]: why.append(f"{r['available_gb']:.1f} GB of memory are available, {s['available_gb']:.1f} are needed")
    if r["swap_gb"] > s["swap_gb"]: why.append(f"{r['swap_gb']:.1f} GB of swap are in use, more than {s['swap_gb']:.1f}: restart the computer or close programs")
    if r["pressure"] >= 2: why.append("macOS says that memory is short")
    if r["disk_gb"] < s["disk_gb"]: why.append(f"{r['disk_gb']:.1f} GB of disk are free, {s['disk_gb']:.1f} are needed")
    if r["load"] > s["load"]: why.append(f"the load is {r['load']:.1f}, more than {s['load']:.1f}")
    return why


def broken(r, first, own, limit):
    """Which limit is passed."""
    s = limit["stop"]
    if r["available_gb"] < s["available_gb"]: return f"only {r['available_gb']:.1f} GB of memory available, the limit is {s['available_gb']:.1f}"
    if r["swap_gb"] - first["swap_gb"] > s["swap_growth_gb"]: return f"swap grew by {r['swap_gb'] - first['swap_gb']:.1f} GB, the limit is {s['swap_growth_gb']:.1f}"
    if r["pressure"] >= s["pressure"]: return "macOS reports critical memory pressure"
    if r["disk_gb"] < s["disk_gb"]: return f"only {r['disk_gb']:.1f} GB of disk free, the limit is {s['disk_gb']:.1f}"
    if own > s["processes"]: return f"the suite has {own} processes, the limit is {s['processes']}"


# --- Watching ---

class Watch:
    def __init__(self, o):
        self.o, self.limit = o, limits(o.memory)
        for v in o.vm:
            if not re.fullmatch(r"wow-[a-z0-9-]+", v): sys.exit(f"guard: {v} isn't one of the suite's VMs")
        os.makedirs(os.path.dirname(o.log), exist_ok=True)
        self.log_file = open(o.log, "a", buffering=1)
        procs, _ = processes()
        if o.pid not in procs: sys.exit("guard: the suite isn't running")
        self.root, self.known, self.since = procs[o.pid], {}, time.time()
        self.first = reading(o.fake)
        self.ending = False   # the suite ended by itself: a VM that is to be kept stays

    def log(self, text):
        self.log_file.write(f"{time.strftime('%Y-%m-%d %H:%M:%S')} {text}\n"); os.fsync(self.log_file.fileno())

    def same(self, p, procs): return p.pid in procs and procs[p.pid].started == p.started

    def own(self, procs):
        """What the suite started and is still there. Once seen it stays ours, also when its parent is gone."""
        self.known = {i: p for i, p in self.known.items() if self.same(p, procs)}
        if self.same(self.root, procs): self.known[self.root.pid] = self.root
        groups = {p.group for p in self.known.values() if p.group in self.known}   # only groups that one of ours leads
        children = collections.defaultdict(list)
        for p in procs.values(): children[p.parent].append(p)
        todo = list(self.known.values()) + [p for p in procs.values() if p.group in groups and p.group != self.root.group]
        seen = set()
        while todo:
            p = todo.pop()
            if p.pid in seen or p.pid == os.getpid(): continue
            seen.add(p.pid); self.known[p.pid] = p; todo += children[p.pid]
        return self.known

    def task(self):
        """What the suite says it's doing, and until when: {"what", "until", "vm"}."""
        try: return json.load(open(self.o.task))
        except (OSError, ValueError, TypeError): return {}

    def line(self, r, procs, all_, t):
        top = sorted(((footprint(p.pid), p) for p in procs.values()), key=lambda x: -x[0])[:3]
        ours = sum(footprint(i) for i in self.known)
        self.log(f"available {r['available_gb']:.1f} GB  swap {r['swap_gb']:.1f} GB  pressure {r['pressure']}  disk {r['disk_gb']:.1f} GB  load {r['load']:.1f}  processes {all_}, ours {len(self.known)} with {ours / 2**30:.1f} GB"
                 f"  | {t.get('what', '-')}  | biggest: " + ", ".join(f"{p.name} {m / 2**30:.1f}" for m, p in top))

    def kill(self, only=None):
        """Ends what's ours, newest first, and again until nothing is left: something may start more meanwhile."""
        for _ in range(40):
            procs, _n = processes(); self.own(procs)
            mine = [p for p in self.known.values() if p.pid != self.root.pid] if only is None else only(procs)
            if self.o.keep_vm and self.ending: keep = {p.pid for p in self.vm_processes(procs)}; mine = [p for p in mine if p.pid not in keep]
            if not mine: return
            for p in sorted(mine, key=lambda p: p.started, reverse=True):
                try: os.kill(p.pid, signal.SIGKILL)
                except OSError: pass
            time.sleep(.05)

    def vm_processes(self, procs):
        """Lima's process for each of our VMs: its number is in the VM's folder, which has our name. When it ends, so does Apple's process that holds the VM's memory."""
        found = []
        for v in self.o.vm:
            for f in ("vz.pid", "ha.pid"):
                path = f"{self.o.lima_home}/{v}/{f}"
                try: pid, written = int(open(path).read()), os.stat(path).st_mtime
                except (OSError, ValueError): continue
                # Not another process that got the number later: it began before its number was written down.
                if pid in procs and procs[pid].started[0] <= written + 2 and written >= self.since - (1e9 if self.o.old_vm else 5): found.append(procs[pid])
        return list({p.pid: p for p in found}.values())

    def stop(self, why):
        self.log(f"STOP: {why}")
        try: open(self.o.log + ".stopped", "w").write(why + "\n")
        except OSError: pass
        # The VM first, as it's the biggest. This is like pulling its plug; it's thrown away anyway.
        self.kill(lambda procs: self.vm_processes(procs))
        self.log("our VM's process is stopped"); self.kill()
        self.log("the suite's processes are stopped")
        root = lambda: self.same(self.root, processes()[0])
        if root():   # it saves and cleans up by itself, if it still can
            try: os.kill(self.root.pid, signal.SIGTERM); os.kill(self.root.pid, signal.SIGCONT)
            except OSError: pass
            until = time.time() + self.o.grace
            while root() and time.time() < until: time.sleep(.2)
            if root():
                self.log("the suite doesn't end by itself: killed"); self.kill()
                try: os.kill(self.root.pid, signal.SIGKILL)
                except OSError: pass
        self.remove_vms(); self.log("done")

    def remove_vms(self):
        for v in self.o.vm:
            if self.o.keep_vm or not os.path.isdir(f"{self.o.lima_home}/{v}"): continue
            try: r = subprocess.run([self.o.limactl, "delete", "-f", v], capture_output=True, timeout=60); self.log(f"deleted the VM {v}: exit {r.returncode}")
            except (OSError, subprocess.SubprocessError) as e: self.log(f"couldn't delete the VM {v}: {type(e).__name__}")

    def go(self):
        c = computer()
        self.log(f"START {c['memory_gb']:.0f} GB, {c['cores']} cores; stops at {json.dumps({k: round(v, 1) for k, v in self.limit['stop'].items()})}; our VMs: {', '.join(self.o.vm) or 'none'}")
        gone = last = 0
        while True:
            now = time.time()
            if last and now - last > EVERY * 3: self.log(f"(nothing for {now - last:.0f} s: the computer stood still or slept)")
            last = now
            procs, all_ = processes(); own = self.own(procs); r, t = reading(self.o.fake), self.task()
            self.line(r, procs, all_, t)
            why = broken(r, self.first, len(own), self.limit)
            if not why and t.get("until") and now > t["until"]: why = f"\"{t.get('what')}\" takes longer than it may"
            if why: self.stop(why); return 3
            if not self.same(self.root, procs):
                # It ended, or crashed. What it left behind is ours to clean up.
                self.ending = True; self.kill(); self.kill(lambda p: [] if self.o.keep_vm else self.vm_processes(p)); self.remove_vms(); self.log("END the suite has ended"); return 0
            time.sleep(EVERY)


def options():
    p = argparse.ArgumentParser(); p.add_argument("what", choices=["watch", "run", "limits"]); p.add_argument("--pid", type=int); p.add_argument("--vm", action="append", default=[])
    p.add_argument("--memory", type=float, default=0, help="GB, of the VM that will run"); p.add_argument("--task"); p.add_argument("--log")
    p.add_argument("--limactl", default="/opt/homebrew/bin/limactl"); p.add_argument("--lima-home", default=os.environ.get("LIMA_HOME") or os.path.expanduser("~/.lima"))
    p.add_argument("--keep-vm", action="store_true", help="leave the VM when the command ends well"); p.add_argument("--old-vm", action="store_true", help="the VM was there before"); p.add_argument("--grace", type=float, default=45); p.add_argument("--fake", help="for the tests")
    args = sys.argv[1:]; cut = args.index("--") if "--" in args else len(args)
    o = p.parse_args(args[:cut]); o.command = args[cut + 1:]
    o.log = o.log or f"{LOGS}/guard-{time.strftime('%Y%m%d-%H%M%S')}.log"
    return o


def start(pid, vms=(), memory=0, task=None, limactl=None, extra=()):
    """Starts a guard for process pid, apart from it. Returns the guard and its log."""
    log = f"{LOGS}/guard-{time.strftime('%Y%m%d-%H%M%S')}-{pid}.log"
    cmd = [sys.executable, "-B", os.path.abspath(__file__), "watch", "--pid", str(pid), "--memory", str(memory), "--log", log] + [x for v in vms for x in ("--vm", v)]
    if task: cmd += ["--task", task]
    if limactl: cmd += ["--limactl", limactl]
    g = subprocess.Popen(cmd + list(extra), stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    for _ in range(50):
        if os.path.exists(log) and os.path.getsize(log): return g, log
        if g.poll() is not None: break
        time.sleep(.1)
    raise RuntimeError("the guard doesn't start")


def main():
    o = options()
    if sys.platform != "darwin": sys.exit("guard: macOS only")
    if o.what == "limits": return print(json.dumps({"computer": computer(), "now": reading(o.fake), "limits": limits(o.memory), "unfit": unfit(reading(o.fake), limits(o.memory))}, indent=1))
    if o.what == "watch": return sys.exit(Watch(o).go())
    why = unfit(reading(o.fake), limits(o.memory))
    if why: sys.exit("guard: not started: " + "; ".join(why))
    if not o.command: sys.exit("guard: run what? guard.py run ... -- <command>")
    child = subprocess.Popen(o.command, start_new_session=True)
    extra = (["--keep-vm"] if o.keep_vm else []) + (["--old-vm"] if o.old_vm else []) + ["--lima-home", o.lima_home]
    try: g, log = start(child.pid, o.vm, o.memory, o.task, o.limactl, extra)
    except RuntimeError as e: child.kill(); sys.exit(f"guard: {e}")
    print(f"guard: {log}", file=sys.stderr)
    while child.poll() is None:
        if g.poll() is not None and child.poll() is None: child.terminate(); sys.exit("guard: it ended, so the command was ended, too")
        time.sleep(.5)
    sys.exit(child.returncode)


if __name__ == "__main__": main()
